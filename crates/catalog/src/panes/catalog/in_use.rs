//! Which projects already use a memory pack for projects, as the Catalog
//! place tells it: the quiet mark on a project's row in the project picker,
//! which also keeps the row from being picked, and the count the side's
//! "Here" fact and the list's row give.
//!
//! A project uses a pack when it set the pack itself, or when it has no pack
//! of its own and the pack is its kind's default. The app learns both from
//! each project's context (`context.project`), read once a visit by the
//! project's first folder, a few at a time ([`Round`]).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::wire::cloud_catalog::browse::Package;
use crate::wire::projects::kinds::Kind;
use crate::wire::projects::kinds::kind_title;
use crate::wire::projects::{PackRead, PackState};

/// What one project's context said of its memory pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectPack {
    /// The project's kind, by the catalog package that names it (such as
    /// `@cortexkit/domain-software`); none for a project with no kind, or a
    /// reply that didn't say.
    pub domain: Option<String>,
    pub pack: PackRead,
}

/// How a project uses a pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Use {
    /// The project set the pack itself.
    Set,
    /// The project has no pack of its own, and the pack is the default of
    /// its kind, named here by the kind's title.
    Default(String),
}

impl Use {
    /// The quiet mark on the project's row in the project picker.
    pub fn mark(&self) -> String {
        match self {
            Self::Set => "In use".into(),
            Self::Default(kind) => format!("In use \u{00b7} default for {kind}"),
        }
    }
}

/// How the project whose context is `read` uses the pack named `package`.
/// None when it uses another pack or none, and when the context doesn't
/// tell: a pack the reply doesn't name, a project with no kind (its fallback
/// is a pack the kinds don't name), or kinds that haven't been read.
pub fn project_use(package: &str, read: &ProjectPack, kinds: Option<&[Kind]>) -> Option<Use> {
    match read.pack.state {
        PackState::Set => (read.pack.pack.as_ref()?.name == package).then_some(Use::Set),
        PackState::Unset => {
            let domain = read.domain.as_deref()?;
            let kind = kinds?.iter().find(|kind| kind.domain == domain)?;
            (kind.default_pack.as_ref()?.name == package)
                .then(|| Use::Default(kind_title(domain, kinds)))
        }
        PackState::Unknown => None,
    }
}

/// How many projects use a pack, and the kinds it is the default of for
/// those that use it by default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Uses {
    pub projects: usize,
    /// The titles of those kinds, each once, in order.
    pub defaults: Vec<String>,
}

impl Uses {
    /// The count, as the list's row says it: "In use by 31 projects".
    pub fn count(&self) -> String {
        format!(
            "In use by {}",
            super::count(self.projects, "project", "projects")
        )
    }

    /// The side's "Here" fact: the count, and whose default the pack is
    /// when some project uses it by default.
    pub fn fact(&self) -> String {
        let Some((last, rest)) = self.defaults.split_last() else {
            return self.count();
        };
        let kinds = if rest.is_empty() {
            last.clone()
        } else {
            format!("{} and {last}", rest.join(", "))
        };
        format!("{} (default for {kinds})", self.count())
    }
}

/// How the projects whose contexts are `reads` use `package`. None for a
/// package that isn't a memory pack for projects.
pub fn uses<'a>(
    package: &Package,
    reads: impl IntoIterator<Item = &'a ProjectPack>,
    kinds: Option<&[Kind]>,
) -> Option<Uses> {
    let for_projects = package
        .memory
        .as_ref()
        .is_some_and(|memory| memory.role == "project");
    if !for_projects {
        return None;
    }
    let mut uses = Uses::default();
    for using in reads
        .into_iter()
        .filter_map(|read| project_use(&package.name, read, kinds))
    {
        uses.projects += 1;
        if let Use::Default(kind) = using {
            uses.defaults.push(kind);
        }
    }
    uses.defaults.sort();
    uses.defaults.dedup();
    Some(uses)
}

/// How many project reads are out at once, so a long list of projects
/// doesn't send Entorhinal a burst of them.
pub const IN_FLIGHT: usize = 4;

/// A round reading taking longer than this logs one line.
const SLOW: Duration = Duration::from_secs(1);

/// One visit's round of project reads: each project by its id and the
/// folder its context is read by, no more than [`IN_FLIGHT`] out at once.
#[derive(Clone, Debug, Default)]
pub struct Round {
    waiting: VecDeque<(String, String)>,
    /// The reads out, by project id, with when each went out.
    out: Vec<(String, Instant)>,
    started: Option<Instant>,
    /// How many reads the round sent.
    sent: usize,
    /// The project whose read took longest so far, and how long.
    slowest: Option<(String, Duration)>,
}

impl Round {
    /// A round over `projects`, each a project id and its folder.
    pub fn new(projects: impl IntoIterator<Item = (String, String)>) -> Self {
        Self {
            waiting: projects.into_iter().collect(),
            ..Self::default()
        }
    }

    /// The reads to send `now`: as many of the waiting ones as fit beside
    /// those still out.
    pub fn start(&mut self, now: Instant) -> Vec<(String, String)> {
        let room = IN_FLIGHT
            .saturating_sub(self.out.len())
            .min(self.waiting.len());
        let started: Vec<(String, String)> = self.waiting.drain(..room).collect();
        if !started.is_empty() {
            self.started.get_or_insert(now);
        }
        self.sent += started.len();
        self.out
            .extend(started.iter().map(|(id, _)| (id.clone(), now)));
        started
    }

    /// The read of project `id` answered `now`, whether with its context or
    /// a failure. An answer for a read that isn't out changes nothing. When
    /// it is the round's last and the round took more than a second, one
    /// line says so, with the slowest project.
    pub fn answered(&mut self, id: &str, now: Instant) {
        let Some(at) = self.out.iter().position(|(out, _)| out == id) else {
            return;
        };
        let (id, sent) = self.out.remove(at);
        let took = now.saturating_duration_since(sent);
        if self.slowest.as_ref().is_none_or(|(_, most)| took > *most) {
            self.slowest = Some((id, took));
        }
        if !self.done() {
            return;
        }
        let total = self.started.map_or(Duration::ZERO, |started| {
            now.saturating_duration_since(started)
        });
        if total > SLOW
            && let Some((slowest, most)) = &self.slowest
        {
            crate::log_line!(
                "catalog: {} project contexts read in {} ms; slowest {slowest} in {} ms",
                self.sent,
                total.as_millis(),
                most.as_millis(),
            );
        }
    }

    /// How many reads are out.
    pub fn out(&self) -> usize {
        self.out.len()
    }

    /// Whether every read of the round has answered.
    pub fn done(&self) -> bool {
        self.waiting.is_empty() && self.out.is_empty()
    }
}

#[cfg(test)]
mod tests;
