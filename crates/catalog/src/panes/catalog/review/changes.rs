//! What differs between a review the person saw and the one that changed
//! or replaced it, fact by fact, so the changed review can say what
//! changed rather than only that something did.
//!
//! Both reviews are compared as checked ([`Assessment`]): each package by
//! its exact name and version, each flow and plugin by the package and
//! version it describes, each plain report by its module, each pair of
//! archives by its package, and the lists to pick from and the sign-ins by
//! the package version they are for. The service's own handles (a
//! review's id, a script's handle, a sign-in's handle) differ between any
//! two reviews and are never a difference here.

use std::collections::{BTreeSet, HashMap};

use super::{Assessment, FleetChange, FlowCard, Line, Pair, Part, PluginCard};
use crate::wire::projects::review::{Need, Pick};

/// One fact that differs between two reviews of the same change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Difference {
    /// A package the earlier review didn't list at this version.
    Added { package: String, version: String },
    /// A package the earlier review listed and this one doesn't.
    Dropped { package: String, version: String },
    /// What the change does to a package, as its fleet row says.
    Change {
        package: String,
        version: String,
        before: Option<FleetChange>,
        after: Option<FleetChange>,
    },
    /// Who published a package, or whether it is CortexKit's own.
    Publisher { package: String, version: String },
    /// Which skill files come with the plugin at this version.
    Skills { package: String, version: String },
    /// A warning a flow didn't have before, as the flow's module wrote it.
    Warning {
        package: String,
        version: String,
        warning: String,
    },
    /// A warning a flow no longer has.
    WarningDropped {
        package: String,
        version: String,
        warning: String,
    },
    /// What a flow can read or change, or what an update changes in that.
    Access { package: String, version: String },
    /// How a flow is described: its title, purpose, explanation, when it
    /// runs, or whether a module describes it at all.
    Described { package: String, version: String },
    /// The script a flow runs: its digest, length or language.
    Script { package: String, version: String },
    /// A module's plain report, by the module's label.
    Report { label: String },
    /// What a plugin connects to, or what its tools may do there.
    Connection { package: String, version: String },
    /// The lists the person picks from for a package.
    Choices { package: String, version: String },
    /// The sign-ins a package needs.
    SignIns { package: String, version: String },
    /// The two archives an update moves a package between.
    Archives { package: String },
    /// How many things use the updated package.
    Uses,
}

impl Difference {
    /// The difference in a sentence.
    pub fn words(&self) -> String {
        match self {
            Self::Added { package, version } => format!("Now includes {package} {version}."),
            Self::Dropped { package, version } => {
                format!("No longer includes {package} {version}.")
            }
            Self::Change {
                package,
                version,
                after,
                ..
            } => match after {
                Some(FleetChange::AlreadyInstalled) => {
                    format!("{package} {version} is already installed.")
                }
                Some(FleetChange::Added) => format!("{package} {version} will be installed."),
                Some(FleetChange::Updated { from }) => {
                    format!("{package} will be updated from {from} to {version}.")
                }
                Some(FleetChange::Removed) => format!("{package} {version} will be removed."),
                None => format!("What happens to {package} {version} changed."),
            },
            Self::Publisher { package, version } => {
                format!("The publisher information for {package} {version} changed.")
            }
            Self::Skills { package, version } => {
                format!("The skills included with {package} {version} changed.")
            }
            Self::Warning {
                package,
                version,
                warning,
            } => format!("New warning for {package} {version}: {warning}"),
            Self::WarningDropped {
                package,
                version,
                warning,
            } => format!("Warning removed for {package} {version}: {warning}"),
            Self::Access { package, version } => {
                format!("The permissions for {package} {version} changed.")
            }
            Self::Described { package, version } => {
                format!("The description of {package} {version} changed.")
            }
            Self::Script { package, version } => {
                format!("The source code of {package} {version} changed.")
            }
            Self::Report { label } => format!("The report from {label} changed."),
            Self::Connection { package, version } => {
                format!("What {package} {version} connects to changed.")
            }
            Self::Choices { package, version } => {
                format!("The choices for {package} {version} changed.")
            }
            Self::SignIns { package, version } => {
                format!("The sign-ins {package} {version} needs changed.")
            }
            Self::Archives { package } => format!("The update files for {package} changed."),
            // The service counts what uses the package; nothing says those
            // uses are people.
            Self::Uses => "The number of uses changed.".into(),
        }
    }
}

/// Everything that differs from `before` in `after`, in `after`'s order.
pub fn differences(before: &Assessment, after: &Assessment) -> Vec<Difference> {
    let mut found = Vec::new();
    lines(&before.packages, &after.packages, &mut found);
    cards(before, after, &mut found);
    plugins(before, after, &mut found);
    reports(&before.parts, &after.parts, &mut found);
    archives(&before.comparable, &after.comparable, &mut found);
    if before.used_by_total != after.used_by_total {
        found.push(Difference::Uses);
    }
    by_package(
        &before.picks,
        &after.picks,
        &mut found,
        |package, version| Difference::Choices { package, version },
    );
    by_package(
        &before.connections,
        &after.connections,
        &mut found,
        |package, version| Difference::SignIns { package, version },
    );
    found
}

/// Something of a review given for one package version, or for several at
/// once: a list to pick from, or a sign-in.
trait OfPackage {
    fn of(&self) -> Vec<(&str, &str)>;
    /// The same, without the service's handles, which differ between any
    /// two reviews.
    fn same(&self, other: &Self) -> bool;
}

impl OfPackage for Pick {
    fn of(&self) -> Vec<(&str, &str)> {
        self.packages
            .iter()
            .map(|one| (one.package.as_str(), one.version.as_str()))
            .collect()
    }

    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

impl OfPackage for Need {
    fn of(&self) -> Vec<(&str, &str)> {
        vec![(&self.package, &self.version)]
    }

    fn same(&self, other: &Self) -> bool {
        (&self.consumer, &self.provider, &self.resource)
            == (&other.consumer, &other.provider, &other.resource)
    }
}

/// One difference for each package version whose things differ between
/// `before` and `after`, in `after`'s order, then `before`'s.
fn by_package<'a, T: OfPackage>(
    before: &'a [T],
    after: &'a [T],
    found: &mut Vec<Difference>,
    difference: impl Fn(String, String) -> Difference,
) {
    let of = |items: &'a [T], at: (&str, &str)| -> Vec<&'a T> {
        items
            .iter()
            .filter(|item| item.of().contains(&at))
            .collect()
    };
    let mut named: Vec<(&str, &str)> = Vec::new();
    for at in after.iter().chain(before).flat_map(OfPackage::of) {
        if !named.contains(&at) {
            named.push(at);
        }
    }
    for at in named {
        let (was, now) = (of(before, at), of(after, at));
        let same = was.len() == now.len() && was.iter().zip(&now).all(|(a, b)| a.same(b));
        if !same {
            found.push(difference(at.0.to_owned(), at.1.to_owned()));
        }
    }
}

fn plugin_map(assessment: &Assessment) -> HashMap<(&str, &str), &PluginCard> {
    assessment
        .plugins()
        .map(|card| ((card.package.as_str(), card.version.as_str()), card))
        .collect()
}

fn plugins(before: &Assessment, after: &Assessment, found: &mut Vec<Difference>) {
    let was = plugin_map(before);
    let now = plugin_map(after);
    for card in after.plugins() {
        let (package, version) = (card.package.clone(), card.version.clone());
        let Some(old) = was.get(&(card.package.as_str(), card.version.as_str())) else {
            found.push(Difference::Described { package, version });
            continue;
        };
        warnings(&old.warnings, &card.warnings, &package, &version, found);
        if old.connector != card.connector {
            found.push(Difference::Connection {
                package: package.clone(),
                version: version.clone(),
            });
        }
        // The update's own rows and permission lists count too: a
        // replacement that removes a different permission or action keeps
        // the same checked access but shows a different change.
        if old.access != card.access || old.update != card.update {
            found.push(Difference::Access { package, version });
        }
    }
    for card in before.plugins() {
        if !now.contains_key(&(card.package.as_str(), card.version.as_str())) {
            found.push(Difference::Described {
                package: card.package.clone(),
                version: card.version.clone(),
            });
        }
    }
}

/// A warning in `after` and not in `before`, and the other way round.
fn warnings(
    before: &[String],
    after: &[String],
    package: &str,
    version: &str,
    found: &mut Vec<Difference>,
) {
    let warned: BTreeSet<&String> = before.iter().collect();
    let warns: BTreeSet<&String> = after.iter().collect();
    for warning in after.iter().filter(|one| !warned.contains(one)) {
        found.push(Difference::Warning {
            package: package.to_owned(),
            version: version.to_owned(),
            warning: warning.clone(),
        });
    }
    for warning in before.iter().filter(|one| !warns.contains(one)) {
        found.push(Difference::WarningDropped {
            package: package.to_owned(),
            version: version.to_owned(),
            warning: warning.clone(),
        });
    }
}

fn by_version(lines: &[Line]) -> HashMap<(&str, &str), &Line> {
    lines
        .iter()
        .map(|line| ((line.name.as_str(), line.version.as_str()), line))
        .collect()
}

fn lines(before: &[Line], after: &[Line], found: &mut Vec<Difference>) {
    let was = by_version(before);
    let now = by_version(after);
    for line in after {
        let (package, version) = (line.name.clone(), line.version.clone());
        let Some(old) = was.get(&(line.name.as_str(), line.version.as_str())) else {
            found.push(Difference::Added { package, version });
            continue;
        };
        if old.change != line.change {
            found.push(Difference::Change {
                package: package.clone(),
                version: version.clone(),
                before: old.change.clone(),
                after: line.change.clone(),
            });
        }
        if old.bundled_skills != line.bundled_skills {
            found.push(Difference::Skills {
                package: package.clone(),
                version: version.clone(),
            });
        }
        if old.origin != line.origin {
            found.push(Difference::Publisher { package, version });
        }
    }
    for line in before {
        if !now.contains_key(&(line.name.as_str(), line.version.as_str())) {
            found.push(Difference::Dropped {
                package: line.name.clone(),
                version: line.version.clone(),
            });
        }
    }
}

fn card_map(assessment: &Assessment) -> HashMap<(&str, &str), &FlowCard> {
    assessment
        .cards()
        .map(|card| ((card.package.as_str(), card.version.as_str()), card))
        .collect()
}

fn cards(before: &Assessment, after: &Assessment, found: &mut Vec<Difference>) {
    let was = card_map(before);
    let now = card_map(after);
    for card in after.cards() {
        let (package, version) = (card.package.clone(), card.version.clone());
        let Some(old) = was.get(&(card.package.as_str(), card.version.as_str())) else {
            found.push(Difference::Described { package, version });
            continue;
        };
        warnings(&old.warnings, &card.warnings, &package, &version, found);
        if old.can_read != card.can_read
            || old.can_change != card.can_change
            || old.access != card.access
        {
            found.push(Difference::Access {
                package: package.clone(),
                version: version.clone(),
            });
        }
        if old.details != card.details
            || (&old.title, &old.purpose, &old.explanation, &old.runs)
                != (&card.title, &card.purpose, &card.explanation, &card.runs)
        {
            found.push(Difference::Described {
                package: package.clone(),
                version: version.clone(),
            });
        }
        let script = |card: &FlowCard| {
            card.script.as_ref().map(|declared| {
                (
                    declared.sha256.clone(),
                    declared.bytes,
                    declared.language.clone(),
                )
            })
        };
        if script(old) != script(card) {
            found.push(Difference::Script { package, version });
        }
    }
    for card in before.cards() {
        if !now.contains_key(&(card.package.as_str(), card.version.as_str())) {
            found.push(Difference::Described {
                package: card.package.clone(),
                version: card.version.clone(),
            });
        }
    }
}

fn report_map(parts: &[Part]) -> HashMap<&str, (&str, &Part)> {
    parts
        .iter()
        .filter_map(|part| match part {
            Part::Report {
                module_id, label, ..
            } => Some((module_id.as_str(), (label.as_str(), part))),
            Part::Flows { .. } | Part::Plugins { .. } => None,
        })
        .collect()
}

fn reports(before: &[Part], after: &[Part], found: &mut Vec<Difference>) {
    let was = report_map(before);
    let now = report_map(after);
    for part in after {
        if let Part::Report {
            module_id, label, ..
        } = part
            && was
                .get(module_id.as_str())
                .is_none_or(|(_, old)| *old != part)
        {
            found.push(Difference::Report {
                label: label.clone(),
            });
        }
    }
    for part in before {
        if let Part::Report {
            module_id, label, ..
        } = part
            && !now.contains_key(module_id.as_str())
        {
            found.push(Difference::Report {
                label: label.clone(),
            });
        }
    }
}

fn archives(before: &[Pair], after: &[Pair], found: &mut Vec<Difference>) {
    let packages: BTreeSet<&str> = before
        .iter()
        .chain(after)
        .map(|pair| pair.package.as_str())
        .collect();
    for package in packages {
        let pair = |pairs: &[Pair]| pairs.iter().find(|pair| pair.package == package).cloned();
        if pair(before) != pair(after) {
            found.push(Difference::Archives {
                package: package.to_owned(),
            });
        }
    }
}
