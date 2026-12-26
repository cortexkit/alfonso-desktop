//! The kinds of project the Kind row offers and names, the kind a new
//! project starts with, and the memory packs the pack picker lists for a
//! kind.

use crate::panes::catalog::selection;
use crate::wire::projects::kinds::{Answer, Installed, Kind, Local, Role};
pub use crate::wire::projects::kinds::{SOFTWARE, kind_name, kind_summary, kind_title};
use crate::wire::projects::{CatalogDefault, Pack};

/// The Kind row's value, and the menu's choice, for a project with none.
pub const NO_KIND: &str = "None";

/// The Kind menu's line while Entorhinal on this computer doesn't give the
/// kinds; the menu then lists the catalog's defaults instead.
pub const KINDS_NOT_YET: &str = "This computer doesn\u{2019}t report kinds of project yet. That comes with the next CortexKit update.";

/// The domains the Kind menu offers, by name: the kinds Entorhinal gives,
/// or where it gives none yet, the catalog defaults it holds. The present
/// kind is always among them.
pub fn kind_choices(
    kinds: Option<&[Kind]>,
    defaults: Option<&[CatalogDefault]>,
    present: Option<&str>,
) -> Vec<String> {
    let mut ids: Vec<String> = match (kinds, defaults) {
        (Some(kinds), _) => kinds.iter().map(|kind| kind.domain.clone()).collect(),
        (None, Some(defaults)) => defaults.iter().map(|one| one.domain.clone()).collect(),
        (None, None) => Vec::new(),
    };
    ids.extend(present.map(str::to_owned));
    ids.sort_by_cached_key(|id| (kind_title(id, kinds).to_lowercase(), id.clone()));
    ids.dedup();
    ids
}

/// The kind a new project starts with, and the line that says why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderKind {
    pub domain: Option<&'static str>,
    pub reason: &'static str,
}

/// The kind a new project in a folder starts with: Software engineering
/// when the folder holds a Git repository, and no kind otherwise.
pub fn folder_kind(git: bool) -> FolderKind {
    if git {
        FolderKind {
            domain: Some(SOFTWARE),
            reason: "Software because the folder holds a Git repository. Its memories use Magic Context\u{2019}s pack for software projects.",
        }
    } else {
        FolderKind {
            domain: None,
            reason: "No kind, because the folder holds no Git repository. Its memories use Magic Context\u{2019}s built-in memory.",
        }
    }
}

/// Whether `folder` holds a Git repository: a `.git` folder, or the `.git`
/// file a worktree or a submodule has in its place.
pub fn holds_git(folder: &std::path::Path) -> bool {
    std::fs::metadata(folder.join(".git")).is_ok_and(|meta| meta.is_dir() || meta.is_file())
}

/// The title over the pack picker.
pub fn picker_title(domain: &str, kinds: Option<&[Kind]>) -> String {
    format!("Memory packs for {} projects", kind_title(domain, kinds))
}

/// The line at the top of a pack picker opened from the Catalog place for
/// a pack that doesn't serve the project's kind, so nothing is picked:
/// `pack` by its short name, `serves` the kinds it is for as the Catalog's
/// "For" fact names them ("Research projects"), and `kind` the project's
/// kind by its title, none when the project has no kind.
pub fn other_kind(pack: &str, serves: &str, kind: Option<&str>) -> String {
    let project = match kind {
        Some(kind) => format!("This project is {kind}."),
        None => "This project has no kind yet.".into(),
    };
    format!("{pack} is for {serves}. {project}")
}

pub const NO_PACKS: &str = "No memory pack serves this kind of project yet.";

/// One pack the picker lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackChoice {
    /// The pack and the version the change would set.
    pub pack: Pack,
    pub first_party: bool,
    pub summary: Option<String>,
    pub status: String,
    pub in_use: bool,
}

impl PackChoice {
    /// The name without its scope.
    pub fn short_name(&self) -> &str {
        self.pack
            .name
            .split_once('/')
            .map_or(&self.pack.name, |(_, name)| name)
    }

    /// The publisher's scope without its `@`.
    pub fn scope(&self) -> &str {
        self.pack
            .name
            .split_once('/')
            .map_or("", |(scope, _)| scope.trim_start_matches('@'))
    }

    /// The line under the picker for this pack, picked. Every pack offered
    /// is already installed, so none asks for trust here.
    pub fn note(&self) -> String {
        CHANGE_NOTE.into()
    }
}

/// The line under the picker for any change picked in it.
pub const CHANGE_NOTE: &str = "Before the pack changes, you see how many memories it affects, and your computer asks you to verify it\u{2019}s you.";

/// The fleet's pin of the pack named `name`, when a project of kind
/// `domain` may switch to it: `installed` must have answered and name
/// exactly one version the fleet selected (an older version still active
/// beside it stands for nothing), and the signed manifest of that very
/// version must make it a project pack that serves `domain`, or that the
/// kind's signed defaults name as its `default`. A project with no kind
/// has none. The catalog's online list never qualifies a pack, and neither
/// does a name alone.
pub fn eligible<'a>(
    name: &str,
    domain: Option<&str>,
    default: Option<&str>,
    installed: Option<&'a Answer<Vec<Installed>>>,
) -> Option<&'a Installed> {
    let domain = domain?;
    let row = selection(name, installed).selected()?;
    // An install record from before Entorhinal reported the fleet's
    // selection says nothing of which version the fleet uses.
    if !matches!(row.local, Local::Selected(_)) || row.kind != "memory-profile" {
        return None;
    }
    let profile = row.memory_profile.as_ref()?;
    let serves = profile.serves.iter().any(|one| one == domain);
    (profile.role == Role::Project && (serves || default == Some(name))).then_some(row)
}

/// The packs the picker lists for a project of kind `domain` (none for no
/// kind): the pack in use leading, as `in_use` names it whatever the
/// installed list says of it, then each pack [`eligible`] for the kind, by
/// name. `default` is the kind's default pack's name ([`default_pack`]).
/// A pack's summary and CortexKit mark come only from the installed row of
/// the very version listed, never from another version or the catalog.
pub fn pack_choices(
    domain: Option<&str>,
    in_use: Option<&Pack>,
    default: Option<&str>,
    installed: Option<&Answer<Vec<Installed>>>,
) -> Vec<PackChoice> {
    let rows = installed
        .and_then(Answer::read)
        .map_or(&[][..], Vec::as_slice);
    let status = |place: &str, name: &str| match (place, Some(name) == default) {
        ("in use", true) => "In use \u{00b7} the default for this kind".into(),
        ("in use", false) => "In use".into(),
        (_, true) => "Installed \u{00b7} the default for this kind".into(),
        (_, false) => "Installed".into(),
    };
    let choice = |pack: Pack, row: Option<&Installed>, place: &str| PackChoice {
        first_party: row.is_some_and(Installed::first_party),
        summary: row
            .and_then(|row| row.memory_profile.as_ref())
            .map(|profile| profile.summary.clone()),
        status: status(place, &pack.name),
        in_use: place == "in use",
        pack,
    };
    let mut choices: Vec<PackChoice> = Vec::new();
    if let Some(pack) = in_use {
        let exact = rows
            .iter()
            .find(|row| row.name == pack.name && row.version == pack.version);
        choices.push(choice(pack.clone(), exact, "in use"));
    }
    let mut names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    for name in names {
        if in_use.is_some_and(|pack| pack.name == name) {
            continue;
        }
        if let Some(row) = eligible(name, domain, default, installed) {
            let pack = Pack {
                name: row.name.clone(),
                version: row.version.clone(),
            };
            choices.push(choice(pack, Some(row), "installed"));
        }
    }
    choices
}

/// The kind's default pack's name, as the signed defaults list names it:
/// from the kinds Entorhinal gives, or from the catalog defaults it holds
/// only where Entorhinal doesn't offer the kinds read at all. A kinds read
/// that failed or hasn't answered names none, since its answer might name
/// another pack.
pub fn default_pack<'a>(
    domain: &str,
    kinds: Option<&'a Answer<Vec<Kind>>>,
    defaults: Option<&'a [CatalogDefault]>,
) -> Option<&'a str> {
    match kinds? {
        Answer::Read(kinds) => kinds
            .iter()
            .find(|kind| kind.domain == domain)?
            .default_pack
            .as_ref()
            .map(|pack| pack.name.as_str()),
        Answer::NotYet => defaults?
            .iter()
            .find(|one| one.domain == domain)
            .map(|one| one.pack.as_str()),
        Answer::Failed => None,
    }
}

#[cfg(test)]
mod tests;
