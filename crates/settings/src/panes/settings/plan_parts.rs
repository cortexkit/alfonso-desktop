//! What a settings card says of its plan besides the settings it changes: a
//! settings file it replaces because nobody can read it, a safety level, a
//! change of CortexKit's own settings file, settings files kept in a project's
//! or workspace's folder, and the projects it reaches. The phone's cards say
//! the same words, since the person may approve a card on either.

use serde_json::Value;

use crate::panes::settings::state::SettingsState;
use crate::settings_card_approval::{
    File, FileOperation, FileScope, Hidden, Level, LevelChange, OwnChange, Parts, Replaced,
    hidden_sides,
};
use crate::visible_text;
use crate::wire::health::ModuleNames;

use super::file_change::{HIDDEN, OTHER_HIDDEN, module_name};
use super::text_of;

/// The title over what changes in CortexKit's own settings file, and what
/// the card calls that file elsewhere.
pub const OWN_SETTINGS: &str = "CortexKit’s own settings";
/// The title over the settings files a plan writes or accepts.
pub const FILES: &str = "Settings files";
const REST_STAYS: &str = "Everything else in this file stays the same.";
const ONLY_COMMENTS: &str = "Only comments changed.";
/// What follows any change of CortexKit's own settings file.
const RECONCILES: &str = "Afterwards, the computer applies the new module settings. Modules may \
     start, stop or restart to match them.";

/// The module id CortexKit's own settings go by.
const OWN: &str = "daemon";

/// The words of a plan's [`Parts`], in the order the card shows them: the
/// unreadable file first, since replacing one reaches the furthest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    pub replaced: Option<Replacing>,
    pub safety_level: Option<String>,
    pub own: Option<OwnSettings>,
    pub files: Vec<FileRow>,
    pub affected: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacing {
    pub sentence: String,
    pub path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnSettings {
    /// A line for each member that differs, or one saying that none does.
    pub lines: Vec<String>,
    pub notes: Vec<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRow {
    /// The name of the module whose settings the file holds.
    pub module: String,
    /// What happens to which file.
    pub says: String,
    /// The project or workspace the file is for.
    pub place: String,
}

/// The words for `parts`. `computer` is the paired computer whose list holds
/// the card; none for this computer's own.
pub fn told(
    parts: &Parts,
    computer: Option<&str>,
    state: &SettingsState,
    names: &ModuleNames,
    project_name: &dyn Fn(&str) -> Option<String>,
    workspace_name: &dyn Fn(&str) -> Option<String>,
) -> Told {
    let module = |id: &str| module_name(state, names, id);
    Told {
        replaced: parts
            .replaced
            .as_ref()
            .map(|replaced| replacing(replaced, computer, &module)),
        safety_level: parts.safety_level.as_ref().map(safety_level),
        own: parts.own.as_deref().map(own_settings),
        files: parts
            .files
            .iter()
            .map(|file| file_row(file, &module, project_name, workspace_name))
            .collect(),
        affected: affected(&parts.affected, project_name),
    }
}

fn replacing(
    replaced: &Replaced,
    computer: Option<&str>,
    module: &dyn Fn(&str) -> String,
) -> Replacing {
    let settings = if replaced.module == OWN {
        OWN_SETTINGS.to_owned()
    } else {
        format!("The settings of {}", module(&replaced.module))
    };
    let on = computer.map_or_else(String::new, |name| format!(" on {name}"));
    Replacing {
        sentence: format!("{settings}{on} can’t be read. Approving replaces them completely."),
        path: replaced.path.as_deref().map(visible_text::folder),
    }
}

fn safety_level(change: &LevelChange) -> String {
    let new = change.new.name();
    match change.old {
        None => format!("Safety level: {new}"),
        Some(Level::Custom) => format!("Safety level: Custom \u{2192} {new}"),
        Some(Level::Named(old)) => format!("Safety level: {} \u{2192} {new}", old.name()),
    }
}

fn own_settings(changes: &[OwnChange]) -> OwnSettings {
    if changes.is_empty() {
        return OwnSettings {
            lines: vec![ONLY_COMMENTS.to_owned()],
            notes: vec![RECONCILES],
        };
    }
    OwnSettings {
        lines: changes.iter().map(own_line).collect(),
        notes: vec![REST_STAYS, RECONCILES],
    }
}

fn own_line(change: &OwnChange) -> String {
    let (old, new) = (change.old.as_ref(), change.new.as_ref());
    let hidden = hidden_sides(old, new);
    // A text can read as the number it now is. In quotes it doesn't.
    let alike = matches!((old, new), (Some(old), Some(new)) if text_of(old) == text_of(new));
    let words = |value: &Value, hidden: Option<Hidden>| match hidden {
        Some(Hidden::One) => HIDDEN.to_owned(),
        Some(Hidden::Different) => OTHER_HIDDEN.to_owned(),
        None if alike => value.to_string(),
        None => text_of(value),
    };
    let name = &change.name;
    match (old, new) {
        (None, Some(new)) => format!("{name}: added, {}", words(new, hidden[1])),
        (Some(old), None) => format!("{name}: removed, was {}", words(old, hidden[0])),
        (Some(old), Some(new)) => format!(
            "{name}: {} \u{2192} {}",
            words(old, hidden[0]),
            words(new, hidden[1])
        ),
        (None, None) => name.clone(),
    }
}

fn file_row(
    file: &File,
    module: &dyn Fn(&str) -> String,
    project_name: &dyn Fn(&str) -> Option<String>,
    workspace_name: &dyn Fn(&str) -> Option<String>,
) -> FileRow {
    // A space at the edge of a folder's name would be lost on the card.
    let (name, folder) = (
        visible_text::folder(&file.file),
        visible_text::folder(&file.folder),
    );
    // A card whose project or workspace has no known name offers no Approve
    // here. It still says which kind of place the file is for.
    let place = match file.scope {
        FileScope::Project => project_name(&file.scope_id).map_or_else(
            || "In one project".into(),
            |name| format!("Project: {name}"),
        ),
        FileScope::Workspace => workspace_name(&file.scope_id).map_or_else(
            || "In one workspace".into(),
            |name| format!("Workspace: {name}"),
        ),
    };
    FileRow {
        module: module(&file.module),
        says: match file.operation {
            FileOperation::Write => format!("Changes {name} in {folder}"),
            // Adopting a file says nothing about who edited it.
            FileOperation::Adopt => format!("Accepts changes to {name} in {folder}"),
            FileOperation::Removed => format!("Accepts that {name} is gone from {folder}"),
        },
        place,
    }
}

/// The projects a plan reaches, by name, and how many have no known one.
fn affected(ids: &[String], project_name: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let names: Vec<String> = ids.iter().filter_map(|id| project_name(id)).collect();
    let unnamed = ids.len() - names.len();
    let known = names.join(", ");
    match (names.is_empty(), unnamed) {
        (true, 0) => None,
        (false, 0) => Some(format!("Projects affected: {known}")),
        (true, _) => Some(format!("Projects affected: {unnamed}")),
        (false, _) => Some(format!("Projects affected: {known} and {unnamed} more")),
    }
}
