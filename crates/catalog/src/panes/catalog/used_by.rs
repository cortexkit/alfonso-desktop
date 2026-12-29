//! What the Catalog side says uses an installed package: Entorhinal's
//! record of each use across the fleet (`catalog.used_by`), read when the
//! package is picked, grouped by what uses it, each group with the words
//! for how that kind of package is used ("Pinned for" a skill, "On for" a
//! flow), and the lines around them.

use std::collections::{HashMap, HashSet};

use crate::wire::cloud_catalog::browse::Kind;
use crate::wire::projects::catalog_uses::{Use, UsedBy, User, UserKind};
use crate::wire::projects::kinds::{Answer, Kind as ProjectKind};

/// The caption over what uses a package.
pub const CAPTION: &str = "Used by";
pub const READING: &str = "Reading what uses it\u{2026}";
pub const FAILED: &str = "What uses it couldn\u{2019}t be read.";
pub const NOT_YET: &str = "This computer doesn\u{2019}t report what uses it yet. That comes with the next CortexKit update.";
pub const NOTHING: &str = "Nothing uses it.";
/// What a plugin's section says when no Fonso can use it, in the rows' words.
pub const NO_FONSO: &str = "No Fonso enabled";
/// Local grants can reach Service Connections before the main computer has
/// received the corresponding names. Count distinct Fonsos, not reporters or
/// uses of a dependency included in an uninstall preview. The counts overlap:
/// adding them would double count, and a count cannot identify a missing user.
pub fn unreported(package: &str, uses: &[Use], enabled_here: Option<u64>) -> Option<u64> {
    let enabled = enabled_here.filter(|count| *count > 0)?;
    let reported = uses
        .iter()
        .filter(|one| {
            one.user.kind == UserKind::Agent
                && one.package.as_deref().is_none_or(|name| name == package)
        })
        .map(|one| &one.user.id)
        .collect::<HashSet<_>>();
    (enabled > reported.len() as u64).then_some(enabled)
}

pub fn local_count(enabled: u64) -> String {
    format!("{} on this computer.", super::mcp::enabled(enabled))
}

pub const MISSING_NAMES: &str = "The Catalog hasn’t received the full list of Fonsos yet.";
/// What a plugin's section adds when only other computers enabled it for its
/// Fonsos.
pub const NOT_HERE: &str = "No Fonso can use it on this computer yet.";
/// The line over a skill's Alfonsos: every Alfonso can load an installed
/// skill, pinned or not.
pub const SKILL_FOUND: &str = "Every Fonso can look it up.";
pub const SKILL_PIN: &str = "Pin or unpin it under Skills in a Fonso\u{2019}s details.";
pub const FLOW_COPIES: &str =
    "Each one runs its own copy, approved on its own card, with its own stored values.";

/// The reads of what uses each package, shared by every window.
#[derive(Clone, Debug, Default)]
pub struct UsedByReads {
    held: HashMap<String, Answer<UsedBy>>,
    out: HashSet<String>,
    /// Packages whose answer is from an earlier visit, or from before a
    /// change to them, and is read again; it stays drawn meanwhile.
    stale: HashSet<String>,
}

impl UsedByReads {
    pub fn of(&self, package: &str) -> Option<&Answer<UsedBy>> {
        self.held.get(package)
    }

    /// Whether `package`'s uses are to be read: never read, or stale, and
    /// no read out.
    pub fn wanted(&self, package: &str) -> bool {
        !self.out.contains(package)
            && (!self.held.contains_key(package) || self.stale.contains(package))
    }

    pub fn sending(&mut self, package: &str) {
        // Only a read started after a change can cover that change.
        self.stale.remove(package);
        self.out.insert(package.to_owned());
    }

    /// The read of `package`'s uses answered; true when what is drawn
    /// changes. A failed read keeps an earlier answer.
    pub fn answered(&mut self, package: &str, answer: Answer<UsedBy>) -> bool {
        self.out.remove(package);
        if answer == Answer::Failed && self.held.contains_key(package) {
            return false;
        }
        if self.held.get(package) == Some(&answer) {
            return false;
        }
        self.held.insert(package.to_owned(), answer);
        true
    }

    /// Everything read is read again when next picked, as on a new visit.
    pub fn visit(&mut self) {
        self.stale.extend(self.held.keys().cloned());
        self.stale.extend(self.out.iter().cloned());
    }

    /// The app ignores late replies when it reconnects or starts a new
    /// visit. Reads started before then must not block fresh ones.
    pub fn retire(&mut self) {
        self.out.clear();
        self.stale.clear();
        self.visit();
    }

    /// `package` changed (updated, removed): its uses are read again.
    pub fn changed(&mut self, package: &str) {
        if self.held.contains_key(package) || self.out.contains(package) {
            self.stale.insert(package.to_owned());
        }
    }
}

/// One line of users: the words for how they use the package, and who.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub label: &'static str,
    pub users: Vec<User>,
}

/// The words before the Alfonsos that use a package of `kind`.
fn agents_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Skill => "Pinned for",
        Kind::Flow | Kind::Ability => "On for",
        Kind::Persona => "Runs on it",
        // The words the plugin and MCP server rows use for the same count.
        Kind::Plugin => "Enabled for",
        Kind::MemoryProfile | Kind::Other => "Used by",
    }
}

/// The users of `uses`, grouped by what they are, in Entorhinal's order
/// within each group: Alfonsos, projects, computers, then kinds of project
/// whose default memory pack it is. A user two modules reported shows once,
/// and a kind of user newer than the app isn't shown.
pub fn groups(kind: Kind, uses: &[Use]) -> Vec<Group> {
    let order = [
        (UserKind::Agent, agents_label(kind)),
        (UserKind::Project, "Used by"),
        (UserKind::Computer, "Used on"),
        (UserKind::Kind, "Default for"),
    ];
    order
        .into_iter()
        .filter_map(|(user_kind, label)| {
            let mut users: Vec<User> = Vec::new();
            for one in uses.iter().filter(|one| one.user.kind == user_kind) {
                if !users.contains(&one.user) {
                    users.push(one.user.clone());
                }
            }
            (!users.is_empty()).then_some(Group { label, users })
        })
        .collect()
}

/// The users of `uses`, each once, in the order [`groups`] draws them.
pub fn users(kind: Kind, uses: &[Use]) -> Vec<User> {
    groups(kind, uses)
        .into_iter()
        .flat_map(|group| group.users)
        .collect()
}

/// The line over the groups, for a kind that has one.
pub fn lead(kind: Kind) -> Option<&'static str> {
    (kind == Kind::Skill).then_some(SKILL_FOUND)
}

/// The line under the groups, for a kind that has one.
pub fn after(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Skill => Some(SKILL_PIN),
        Kind::Flow => Some(FLOW_COPIES),
        _ => None,
    }
}

/// The line under a plugin's Fonsos while none of them can use it on this
/// computer: the list names whom any computer enabled it for, and the plugin's
/// own row, right beside it, counts this computer only (`enabled_here`).
pub fn not_here(kind: Kind, uses: &[Use], enabled_here: Option<u64>) -> Option<&'static str> {
    let named = uses.iter().any(|one| one.user.kind == UserKind::Agent);
    (kind == Kind::Plugin && named && enabled_here == Some(0)).then_some(NOT_HERE)
}

/// What the section says while it has no groups to draw: still reading,
/// a read that failed or isn't offered, or nothing using the package of
/// `kind`, which for a plugin is the rows' "No Fonso enabled".
pub fn status(kind: Kind, read: Option<&Answer<UsedBy>>) -> Option<&'static str> {
    match read {
        None => Some(READING),
        Some(Answer::Failed) => Some(FAILED),
        Some(Answer::NotYet) => Some(NOT_YET),
        Some(Answer::Read(used)) if used.users.is_empty() && kind == Kind::Plugin => Some(NO_FONSO),
        Some(Answer::Read(used)) if used.users.is_empty() => Some(NOTHING),
        Some(Answer::Read(_)) => None,
    }
}

/// A kind of project's name, for a kind whose default the pack is:
/// "Software engineering projects".
pub fn kind_name(domain: &str, kinds: Option<&[ProjectKind]>) -> String {
    format!(
        "{} projects",
        crate::wire::projects::kinds::kind_title(domain, kinds)
    )
}

/// How the side says "all of them" for `n` users: "both" for two, "all
/// three" up to ten, "all 12" past it. One user is named instead.
pub fn all_of(n: usize) -> String {
    match n {
        2 => "both".into(),
        n => format!("all {}", number(n)),
    }
}

/// `n` in words up to ten, as the side writes small counts, else in digits.
pub fn number(n: usize) -> String {
    const WORDS: [&str; 11] = [
        "no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    WORDS
        .get(n)
        .map_or_else(|| n.to_string(), |word| (*word).to_owned())
}

#[cfg(test)]
mod tests;
