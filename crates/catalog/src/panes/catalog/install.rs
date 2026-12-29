//! The Catalog's package pane: the action it offers for a package that
//! isn't installed, and the line under it.
//!
//! Install on the package opens a review of the version in the catalog.
//! Only Install in that review saves the choice. Neither press is repeated
//! automatically.

use crate::wire::cloud_catalog::browse::{Kind, Package};

/// The button of an installable package that isn't installed yet.
pub const REVIEW: &str = "Install";
/// The line under it for a skill.
pub const SKILL_NOTE: &str = "Installs on all your computers. Every Fonso can then look it up. To keep it in a Fonso\u{2019}s prompt, choose Pinned for it under Skills in that Fonso\u{2019}s details.";
/// The line under it for a flow.
pub const FLOW_NOTE: &str = "Installs on your computers that run automations. It stays off until you approve it for a Fonso.";
/// Installing a plugin connects nothing and grants no Alfonso its tools.
pub const PLUGIN_NOTE: &str = "Installs on all your computers. Nothing connects until you sign in, and no Fonso uses its tools until you choose to let it.";
/// Installing an ability does not grant any Alfonso access to it.
pub const ABILITY_NOTE: &str = "Installs on your computers that support this ability. It stays off until you choose what a Fonso may access and verify it\u{2019}s you on that computer.";
/// The line under it for a persona.
pub const PERSONA_NOTE: &str = "Use this persona when you hire a Fonso or change an existing Fonso\u{2019}s persona. Its automations install only on your computers that run automations.";
/// The button of a project memory pack.
pub const USE: &str = "Use for a project\u{2026}";
/// The line under it.
pub const USE_NOTE: &str = concat!(
    "You pick the project, see how many memories it touches, and ",
    crate::panes::computer_check::verify_its_you!(mid),
    "."
);

/// What the side offers for a package.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offered {
    /// Add to the fleet without turning anything on for an Alfonso.
    Install,
    /// A project memory pack is used for a project, through the Projects
    /// place's own change of pack.
    UseForProject,
    /// No action here, including when this computer can't run an ability.
    Nothing,
}

pub fn offered(package: &Package) -> Offered {
    match package.kind {
        // A plugin from the catalog installs as the others do; connecting
        // it and choosing what it may reach stay separate steps.
        Kind::Skill | Kind::Persona | Kind::Flow | Kind::Plugin => Offered::Install,
        // Only a computer the ability supports can start its review.
        Kind::Ability if super::ability_facts(package).is_some_and(super::for_this_computer) => {
            Offered::Install
        }
        // Only a pack for projects can be a project's pack; the others
        // (the one about the person, say) aren't picked per project.
        Kind::MemoryProfile
            if package
                .memory
                .as_ref()
                .is_some_and(|memory| memory.role == "project") =>
        {
            Offered::UseForProject
        }
        Kind::MemoryProfile | Kind::Ability | Kind::Other => Offered::Nothing,
    }
}

/// The line under Install: what installing a package of `kind` does, and
/// where it is used from then.
pub fn install_note(kind: Kind) -> &'static str {
    match kind {
        Kind::Flow => FLOW_NOTE,
        Kind::Ability => ABILITY_NOTE,
        Kind::Plugin => PLUGIN_NOTE,
        Kind::Persona => PERSONA_NOTE,
        _ => SKILL_NOTE,
    }
}

/// What the side's button does when pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Opens the review of adding the package.
    Review,
    /// Opens the project picker, which hands over to the Projects place.
    PickProject,
}

/// The side's button and the line under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub button: String,
    pub enabled: bool,
    pub press: Press,
    pub line: String,
}

/// The side's action for `package`; none for a package nothing is offered
/// for. `listed` says Entorhinal's record of what's installed lists the
/// package at some version: then what uses it, its update and its removal
/// stand in the action's place.
pub fn action(package: &Package, listed: bool) -> Option<Action> {
    match offered(package) {
        Offered::Nothing => None,
        Offered::UseForProject => Some(Action {
            button: USE.into(),
            enabled: true,
            press: Press::PickProject,
            line: USE_NOTE.into(),
        }),
        Offered::Install if listed => None,
        Offered::Install => Some(Action {
            button: REVIEW.into(),
            enabled: true,
            press: Press::Review,
            line: install_note(package.kind).into(),
        }),
    }
}

#[cfg(test)]
mod tests;
