use std::borrow::Cow;

use crate::paths;
use crate::wire::projects::{Failure, Listing, Project, Write};

use super::Reading;

pub mod browse;
pub mod remote;

pub const LABEL: &str = "Folders";
pub const PICK: &str = "Add a folder…";
pub const PICK_TITLE: &str = "Choose a project folder";
pub const ADD: &str = "Add";
pub const REMOVE: &str = "Remove";
pub const STARTS: &str = "where it starts";
pub const OTHER_FOLDER: &str = "It and its workers may work here.";
pub const READING: &str = "Reading its project folders…";
pub const FAILED: &str = "The folders can’t be read right now.";
pub const NO_PROJECT: &str = "This Fonso has no project folders.";
pub const EMPTY: &str = "This project has no folders on this computer.";
pub const ADDING: &str = "Adding the folder…";
pub const REMOVING: &str = "Removing the folder…";

pub fn add_to(project: &str) -> String {
    format!("Add a folder to {project}")
}

pub fn remove_label(folder: &str) -> String {
    format!("Remove {folder}")
}

/// A folder's own name, also of a folder on a paired computer with another
/// system than this one.
pub fn folder_name(path: &str) -> &str {
    match paths::name(path.trim_end_matches(['/', '\\'])) {
        "" => path,
        name => name,
    }
}

pub struct Folder<'a> {
    pub path: &'a str,
    start: Option<Start>,
    /// The Alfonso's start may depend on it, or nothing has shown yet that
    /// it doesn't: a paired holder's folder is never removed then. A folder
    /// on this computer never is.
    protected: bool,
}

impl Folder<'_> {
    pub fn starts(&self) -> bool {
        self.start.is_some()
    }

    pub fn protected(&self) -> bool {
        self.protected
    }

    pub fn can_remove(&self) -> bool {
        !self.starts() && !self.protected
    }

    pub fn detail(&self, project: &str) -> Cow<'static, str> {
        match self.start {
            Some(Start::Exact) => format!("Its chat starts in this folder of {project}.").into(),
            Some(Start::Inside) => {
                format!("Its chat starts inside this folder of {project}.").into()
            }
            Some(Start::First) => format!("The first folder of its project, {project}.").into(),
            None => OTHER_FOLDER.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    Exact,
    Inside,
    First,
}

#[derive(Clone, Copy)]
pub struct StartingFolder(Option<(usize, Start)>);

impl StartingFolder {
    pub fn find(roots: &[String], working_root: Option<&str>) -> Self {
        // The details reply gives the Alfonso’s starting path. Only fall back
        // to the first folder when the reply leaves that path out.
        let Some(working_root) = working_root else {
            return Self(roots.first().map(|_| (0, Start::First)));
        };
        let depth = |root: &String| paths::depth_of(root, working_root);
        let around = roots
            .iter()
            .enumerate()
            .filter_map(|(index, root)| Some((index, depth(root)?)));
        // The deepest one; of several names for the same folder, the first.
        let deepest = around.rev().max_by_key(|(_, depth)| *depth);
        Self(deepest.map(|(index, _)| {
            let exact = paths::depth_of(working_root, &roots[index]).is_some();
            (index, if exact { Start::Exact } else { Start::Inside })
        }))
    }

    pub fn row(self, roots: &[String], index: usize) -> Folder<'_> {
        Folder {
            path: &roots[index],
            start: self
                .0
                .filter(|(start, _)| *start == index)
                .map(|(_, start)| start),
            protected: false,
        }
    }

    pub fn rows(self, roots: &[String]) -> impl Iterator<Item = Folder<'_>> {
        (0..roots.len()).map(move |index| self.row(roots, index))
    }
}

pub fn refusal<'a>(failure: &Failure, registry: Option<&'a Listing>) -> Cow<'a, str> {
    refusal_on(failure, registry, false)
}

fn refusal_on<'a>(failure: &Failure, registry: Option<&'a Listing>, paired: bool) -> Cow<'a, str> {
    match failure {
        Failure::RootConflict(owner) => match owner
            .as_deref()
            .and_then(|id| registry?.project(id))
            .filter(|project| !project.name.is_empty())
        {
            Some(project) => format!("That folder belongs to {}.", project.name).into(),
            None => "That folder belongs to another project.".into(),
        },
        Failure::Refusal(code) => match code.as_str() {
            "root_not_found" => "This folder couldn’t be found.".into(),
            "last_root" => "The project must keep at least one folder.".into(),
            "operator_declined"
            | "operator_presence_unavailable"
            | "operator_approval_stale"
            | "operator_confirmation_busy" => {
                let words = if paired {
                    failure.paired_words()
                } else {
                    failure.words()
                };
                words.replace('\'', "’").into()
            }
            "project_rootless" => crate::wire::projects::ROOTLESS.into(),
            _ => "The folder change was refused.".into(),
        },
        // A folder change names no Alfonso, so a name clash reads as any
        // other refusal of it.
        Failure::NameConflict(_) | Failure::SupervisorLinks(_) => {
            "The folder change was refused.".into()
        }
        Failure::PeerTooOld(_) | Failure::FolderNotApproved(_) | Failure::NotVerified => {
            failure.words().into()
        }
        Failure::Unanswered => super::UNANSWERED.into(),
    }
}

#[derive(Default)]
pub struct Folders {
    pub listing: Reading<Listing>,
    picked: Option<String>,
    sending: Option<bool>,
    failure: Option<Failure>,
    pub picker_problem: Option<&'static str>,
    refresh_failed: bool,
    /// The list was read from the paired computer that holds the Alfonso.
    there: bool,
    /// The holder's resolution of the starting path: what it was asked for,
    /// the number of its request, and its answer.
    resolve: Option<remote::Resolving>,
    /// The number of the last resolution request, so each one is told
    /// apart from every earlier one.
    resolves: u64,
    /// The listed folder a removal on its way to the holder removes.
    removing: Option<remote::Removal>,
    /// The folder an addition from the holder's picker on its way adds.
    adding: Option<remote::Addition>,
    /// The list must be read again where a removal went before anything
    /// else is removed.
    refresh: Option<remote::Refresh>,
}

impl Folders {
    fn registry(&self) -> Option<&Listing> {
        match &self.listing {
            Reading::Read(list) => Some(list),
            _ => None,
        }
    }

    pub fn project(&self, id: &str) -> Option<&Project> {
        self.registry()?.project(id)
    }

    pub fn picked(&self) -> Option<&str> {
        self.picked.as_deref()
    }

    pub fn available(&self, id: &str) -> bool {
        self.sending.is_none()
            && !self.refresh_failed
            && self
                .project(id)
                .is_some_and(|project| project.roots.is_some())
    }

    pub fn can_pick(&self, id: &str) -> bool {
        self.available(id) && self.picked.is_none()
    }

    pub fn pick(&mut self, id: &str, path: String) -> bool {
        if !self.can_pick(id) || path.is_empty() {
            return false;
        }
        self.picked = Some(path);
        self.picker_problem = None;
        self.failure = None;
        true
    }

    pub fn cancel(&mut self) -> bool {
        if self.sending.is_some() || self.picked.take().is_none() {
            return false;
        }
        self.failure = None;
        true
    }

    pub fn add(&self, id: &str) -> Option<Write> {
        self.available(id).then_some(())?;
        Some(Write::add_root(id, self.picked()?))
    }

    pub fn remove(&self, id: &str, path: &str, working_root: Option<&str>) -> Option<Write> {
        if !self.can_pick(id) {
            return None;
        }
        let roots = self.project(id)?.roots.as_deref()?;
        StartingFolder::find(roots, working_root)
            .rows(roots)
            .any(|folder| folder.path == path && folder.can_remove())
            .then(|| Write::remove_root(id, path))
    }

    pub fn start_change(&mut self, adding: bool) {
        self.sending = Some(adding);
        self.picker_problem = None;
        self.failure = None;
    }

    pub fn finish_change(&mut self, result: Result<Option<Listing>, Failure>) {
        self.sending = None;
        match result {
            Ok(Some(list)) => {
                self.picked = None;
                self.listing = Reading::Read(list);
            }
            Ok(None) => {
                // Keep the last list in view, but don't act on it after a change
                // when the app can't tell which folders are still registered.
                self.picked = None;
                self.refresh_failed = true;
            }
            Err(error) => self.failure = Some(error),
        }
    }

    pub fn notice(&self) -> Option<Cow<'_, str>> {
        self.notice_with_prompt(None)
    }

    pub fn notice_with_prompt(
        &self,
        prompt: Option<&crate::wire::settings::lifecycle::OperatorPrompt>,
    ) -> Option<Cow<'_, str>> {
        match self.sending {
            Some(true) => Some(ADDING.into()),
            Some(false) => Some(REMOVING.into()),
            None if self.refresh_failed => Some(FAILED.into()),
            None => self
                .failure
                .as_ref()
                .map(|error| {
                    let first = refusal(error, self.registry());
                    if error.cannot_ask() && !self.there {
                        Cow::Owned(
                            crate::wire::projects::cannot_ask_words(&first, prompt).into_owned(),
                        )
                    } else {
                        first
                    }
                })
                .or_else(|| self.picker_problem.map(Cow::Borrowed)),
        }
    }

    pub fn refused(&self) -> bool {
        self.failure.is_some() || self.refresh_failed || self.picker_problem.is_some()
    }

    /// Whether the last folder change was refused locally because this
    /// computer couldn't ask the person (never for a paired holder).
    pub fn cannot_ask(&self) -> bool {
        !self.there
            && self
                .failure
                .as_ref()
                .is_some_and(|error| error.cannot_ask())
    }

    /// The app's own sentence for that refusal before any service advice.
    pub fn cannot_ask_first(&self) -> Option<String> {
        if !self.cannot_ask() {
            return None;
        }
        self.failure
            .as_ref()
            .map(|error| refusal(error, self.registry()).into_owned())
    }

    /// Drops that local cannot-ask refusal once the service can ask again.
    pub fn clear_cannot_ask(&mut self) -> bool {
        if !self.cannot_ask() {
            return false;
        }
        self.failure = None;
        true
    }
}

#[cfg(test)]
mod tests;
