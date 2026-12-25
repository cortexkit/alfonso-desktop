//! What the app already holds of a copy's source when the editor opens on
//! it: the summary and base the copy keeps from its original. The editor
//! reads nothing of its own for this; it takes what the Catalog's lists
//! answered, and leaves unknown what they didn't say.

use alfonso_core::panes::catalog::installed_row;
use alfonso_core::panes::persona_editor::Entry;
use alfonso_core::panes::persona_editor::Start;
use alfonso_core::panes::persona_editor::draft::SourceFacts;
use alfonso_core::wire::cloud_catalog::browse::Kind;

use crate::panes::catalog::personas::{HERE, private_row};
use crate::state::{App, WindowId};

/// What window `which` holds of the source of the copy `entry` opens on.
/// Nothing for a new persona or an edit.
pub(super) fn facts(s: &App, which: WindowId, entry: &Entry) -> SourceFacts {
    match &entry.start {
        Start::ForkCatalog { release, .. } => {
            // The Catalog's list gives each package's latest summary and
            // nothing of what it builds on. The summary is the source's
            // only when the version installed, the one copied, is that
            // latest one.
            let summary = s
                .data
                .cloud_catalog
                .packages
                .iter()
                .flatten()
                .find(|package| {
                    package.kind == Kind::Persona && package.name == release.name.as_str()
                })
                .filter(|package| {
                    package.version == release.version.as_str()
                        && installed_row(package, s.data.cloud_catalog.installed.as_ref())
                            .is_some_and(|installed| installed.version == package.version)
                })
                .map(|package| package.summary.clone());
            SourceFacts {
                summary,
                builds_on: None,
            }
        }
        Start::ForkPrivate { slot, .. } => {
            // The private list is of this computer, over the connection it
            // was read on: a copy opened over another says nothing of it.
            if entry.computer.as_str() != HERE || s.data.persona_list.generation != entry.generation
            {
                return SourceFacts::default();
            }
            private_row(s, which, slot).map_or_else(SourceFacts::default, |row| SourceFacts {
                summary: Some(row.description().to_owned()),
                builds_on: row.extends().map(|base| base.cloned()),
            })
        }
        Start::New | Start::Edit { .. } => SourceFacts::default(),
    }
}
