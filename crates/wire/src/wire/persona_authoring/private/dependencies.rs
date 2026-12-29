//! Which exact package versions a private persona's save pins, and where
//! each one comes from.
//!
//! The caller supplies one installed selection: for each Catalog package the
//! person's draft may newly refer to, the package's name, kind and the exact
//! version installed, as the caller read it under one revision. Catalog is
//! never asked from here, and a version is never chosen in its place.
//!
//! An edit's direct package references are its Catalog base, its Catalog
//! skills and its Catalog flows. A capability, a GitHub skill and the
//! built-in base pin no package. A reference the edited version already had
//! keeps the pin it was saved with; a new one takes the installed version;
//! a pin that no direct reference accounts for is one the service allowed
//! and is kept as it was.

use std::collections::{BTreeMap, BTreeSet};

use super::super::{Base, Body, ExactVersion, PackageName, Packages, Requires, SkillSource};
use super::{Blocked, Content};

/// What kind of Catalog package an installed entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PackageKind {
    /// A persona, as a base or a fork's source.
    Persona,
    Skill,
    Flow,
}

/// One installed package as the caller's selection lists it. The version is
/// kept as given, so a range or a malformed version is seen and refused when
/// it is used instead of being taken for an exact one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub name: PackageName,
    pub kind: PackageKind,
    pub version: String,
}

/// The caller's installed selection under one revision. The revision is the
/// caller's and is never reused for different contents, so a write built
/// from one selection can be checked against the selection current when it
/// is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledSelection {
    pub revision: u64,
    pub installed: Vec<Installed>,
}

impl InstalledSelection {
    /// The one exact version installed for `name` as `kind`. No entry, more
    /// than one entry, another kind or a version that isn't exact all block.
    pub fn pin(&self, name: &PackageName, kind: PackageKind) -> Result<ExactVersion, Blocked> {
        let mut matches = self.installed.iter().filter(|entry| &entry.name == name);
        let Some(first) = matches.next() else {
            return Err(Blocked::NotInstalled { name: name.clone() });
        };
        let others: Vec<&Installed> = matches.collect();
        if !others.is_empty() {
            let name = name.clone();
            return Err(
                if others.iter().all(|entry| entry.version == first.version) {
                    Blocked::Duplicate { name }
                } else {
                    Blocked::TwoVersions { name }
                },
            );
        }
        if first.kind != kind {
            return Err(Blocked::WrongKind { name: name.clone() });
        }
        ExactVersion::parse(&first.version).ok_or_else(|| Blocked::NotExact { name: name.clone() })
    }
}

/// The installed selection's revision a flat draft's base uses: none for no
/// base or the built-in one, which pin nothing. A Catalog base must be
/// installed at exactly one exact version, though the request names it
/// without a version and the service resolves it when the save arrives.
pub fn base_selection(
    base: Option<&Base>,
    selection: Option<&InstalledSelection>,
) -> Result<Option<u64>, Blocked> {
    let Some(Base::Catalog(name)) = base else {
        return Ok(None);
    };
    let selection = selection.ok_or_else(|| Blocked::NoSelection { name: name.clone() })?;
    selection.pin(name, PackageKind::Persona)?;
    Ok(Some(selection.revision))
}

/// The pins an edit sends, and the installed selection's revision they
/// used, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditPins {
    pub requires: Requires,
    pub selection_revision: Option<u64>,
}

/// The `requires` an edit of `loaded` to `body` sends: [`pins`], for a draft
/// that builds on what `loaded` builds on. A Catalog base moves to
/// `base_version` when the edit names one. The service offered that version,
/// so it isn't looked up in `selection`; the service checks it on the save.
pub fn edit_pins(
    loaded: &Content,
    body: &Body,
    base_version: Option<&ExactVersion>,
    selection: Option<&InstalledSelection>,
) -> Result<EditPins, Blocked> {
    if body.extends != loaded.body.extends {
        return Err(Blocked::BaseChanged);
    }
    let mut pins = pins(loaded, body, selection)?;
    if let (Some(version), Some(Base::Catalog(name))) = (base_version, &body.extends) {
        let packages = &mut pins.requires.packages.0;
        packages.insert(name.clone(), version.clone());
    }
    Ok(pins)
}

/// The `requires` that saving `loaded` as `body` sends.
///
/// A Catalog base or Catalog skill `loaded` declares must be pinned in its
/// `requires`; a flow may be unpinned, and stays so while the draft keeps
/// it, whatever its need. A reference is kept when the draft still declares
/// the same package as the same kind; a pin is dropped only when no direct
/// reference of the draft uses its name and it belonged to a direct
/// reference of `loaded`. A new reference takes the installed version, which
/// must equal any pin of that name already kept.
pub fn pins(
    loaded: &Content,
    body: &Body,
    selection: Option<&InstalledSelection>,
) -> Result<EditPins, Blocked> {
    let held = &loaded.requires.packages.0;
    let before = direct(&loaded.body);
    if let Some((name, _)) = before
        .iter()
        .find(|(name, kind)| *kind != PackageKind::Flow && !held.contains_key(name))
    {
        return Err(Blocked::Unpinned { name: name.clone() });
    }
    let after = direct(body);
    let named_after: BTreeSet<&PackageName> = after.iter().map(|(name, _)| name).collect();
    let mut pins: BTreeMap<PackageName, ExactVersion> = held.clone();
    for (name, _) in &before {
        if !named_after.contains(name) {
            pins.remove(name);
        }
    }
    let mut selection_revision = None;
    for (name, kind) in after.difference(&before) {
        let selection = selection.ok_or_else(|| Blocked::NoSelection { name: name.clone() })?;
        let version = selection.pin(name, *kind)?;
        match pins.get(name) {
            Some(kept) if *kept != version => {
                return Err(Blocked::PinConflict { name: name.clone() });
            }
            Some(_) => {}
            None => {
                pins.insert(name.clone(), version);
            }
        }
        selection_revision = Some(selection.revision);
    }
    Ok(EditPins {
        requires: Requires {
            packages: Packages(pins),
        },
        selection_revision,
    })
}

/// The Catalog packages a body refers to directly, each with the kind it is
/// declared as.
fn direct(body: &Body) -> BTreeSet<(PackageName, PackageKind)> {
    let base = match &body.extends {
        Some(Base::Catalog(name)) => Some((name.clone(), PackageKind::Persona)),
        Some(Base::Builtin) | None => None,
    };
    let skills = body.skills.iter().filter_map(|skill| match skill.source() {
        SkillSource::Package(name) => Some((name.clone(), PackageKind::Skill)),
        SkillSource::Github(_) | SkillSource::Folder(_) => None,
    });
    let flows = body
        .flows
        .iter()
        .map(|flow| (flow.flow.clone(), PackageKind::Flow));
    base.into_iter().chain(skills).chain(flows).collect()
}
