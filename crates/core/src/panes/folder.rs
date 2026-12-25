//! Navigation and words for a folder opened in the document reader.

use crate::{
    links::{folder_child, folder_path},
    model::number,
    wire::{
        artifacts,
        folders::{Entry, Failure, Kind, Listing},
    },
};

pub const WIDTH: f32 = 1180.;
pub const LIST_WIDTH: f32 = 340.;
pub const TWO_COLUMNS: f32 = 760.;
pub const PICK_FILE: &str = "Pick a file to read it here. A folder opens in this list.";
pub const READING: &str = "Reading folder…";
pub const EMPTY: &str = "This folder is empty.";
pub const LIST_LABEL: &str = "Folder contents";
pub const OPEN_MANAGER: &str = "Open in file manager";

pub fn dialog_height(viewport: f32) -> f32 {
    (viewport - 126.).max(200.).min(viewport)
}

#[derive(Debug)]
struct Place {
    path: String,
    cursor: Option<String>,
}

/// A trail of folders entered from the link. Moving up retraces that trail,
/// not the path reported by the host, which may have resolved a symbolic link.
#[derive(Debug)]
pub struct View {
    trail: Vec<Place>,
    answer: Option<Result<Listing, Failure>>,
    file: Option<String>,
    focused_file: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Columns {
    Both,
    List,
    File,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Open {
    Folder,
    File(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    Nowhere,
    List,
    Parent,
}

pub fn name(path: &str) -> &str {
    let path = folder_path(path);
    path.rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", number(n as f64), if n == 1 { one } else { many })
}

pub fn detail(path: &str, listing: Option<&Listing>) -> String {
    let counts = listing.map_or(String::new(), |listing| {
        if listing.truncated {
            count(listing.total, "entry", "entries")
        } else {
            let folders = listing
                .entries
                .iter()
                .filter(|entry| entry.kind == Kind::Folder)
                .count();
            let files = listing.entries.len() - folders;
            match (folders, files) {
                (0, _) => count(files, "file", "files"),
                (_, 0) => count(folders, "folder", "folders"),
                _ => format!(
                    "{}, {}",
                    count(folders, "folder", "folders"),
                    count(files, "file", "files")
                ),
            }
        }
    });
    if counts.is_empty() {
        format!("Folder · {path}")
    } else {
        format!("Folder · {counts} · {path}")
    }
}

pub fn truncated(listing: &Listing) -> Option<String> {
    listing.truncated.then(|| {
        format!(
            "Showing the first {} of {}.",
            number(listing.entries.len() as f64),
            count(listing.total, "entry", "entries")
        )
    })
}

pub fn entry_size(entry: &Entry) -> Option<String> {
    (entry.kind == Kind::File).then(|| entry.size.map(size).unwrap_or_else(|| "—".into()))
}

fn size(bytes: u64) -> String {
    artifacts::size(bytes).replace(".0 ", " ")
}

pub fn shown_path(path: &str, home: Option<&str>) -> String {
    home.and_then(|home| path.strip_prefix(home))
        .filter(|tail| tail.is_empty() || tail.starts_with(['/', '\\']))
        .map_or_else(|| path.into(), |tail| format!("~{tail}"))
}

pub fn file_detail(view: &View, kind: Option<artifacts::Kind>) -> String {
    let bytes = view
        .picked()
        .and_then(|path| {
            view.listing()?
                .entries
                .iter()
                .find(|entry| folder_child(view.path(), &entry.name).as_deref() == Some(path))
        })
        .and_then(|entry| entry.size);
    [
        kind.map(|kind| artifacts::kind_word(kind).to_owned()),
        bytes.map(size),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

pub fn failure_words(failure: &Failure) -> &str {
    match failure {
        Failure::Missing => "The folder isn’t there anymore.",
        Failure::Denied => "This computer doesn’t let the app open this folder.",
        Failure::NotAFolder => "This isn’t a folder.",
        Failure::NotAbsolute => "The link doesn’t name a whole path.",
        Failure::CallerNotPhone | Failure::InvalidParams => "This folder couldn’t be read.",
        Failure::Other(words) => words,
    }
}

pub fn hints(view: &View, width: f32) -> Vec<(&'static [&'static str], &'static str)> {
    let mut hints = Vec::new();
    if view.columns(width) != Columns::File
        && view
            .listing()
            .is_some_and(|listing| !listing.entries.is_empty())
    {
        hints.push((&["↑", "↓"][..], "Move"));
        hints.push((&["→"][..], "Open"));
    }
    match view.back_target(width) {
        Back::Nowhere => {}
        Back::List => hints.push((&["←"][..], "Back to list")),
        Back::Parent => hints.push((&["←"][..], "Up")),
    }
    hints.push((super::document::FileCommand::CopyPath.keys(), "Copy path"));
    hints
}

impl View {
    pub fn new(path: &str) -> Self {
        Self {
            trail: vec![Place {
                path: folder_path(path).into(),
                cursor: None,
            }],
            answer: None,
            file: None,
            focused_file: false,
        }
    }

    pub fn path(&self) -> &str {
        &self.trail.last().expect("the linked root stays open").path
    }

    pub fn breadcrumbs(&self) -> impl ExactSizeIterator<Item = &str> {
        self.trail.iter().map(|place| name(&place.path))
    }

    pub fn listing(&self) -> Option<&Listing> {
        self.answer.as_ref()?.as_ref().ok()
    }

    pub fn waiting(&self) -> bool {
        self.answer.is_none()
    }

    pub fn notice(&self) -> Option<&str> {
        match &self.answer {
            None => Some(READING),
            Some(Ok(listing)) if listing.entries.is_empty() => Some(EMPTY),
            Some(Ok(_)) => None,
            Some(Err(failure)) => Some(failure_words(failure)),
        }
    }

    pub fn cursor(&self) -> Option<usize> {
        let name = self.trail.last()?.cursor.as_ref()?;
        self.listing()?
            .entries
            .iter()
            .position(|entry| &entry.name == name)
    }

    pub fn picked(&self) -> Option<&str> {
        self.file.as_deref()
    }

    pub fn land(&mut self, answer: Result<Listing, Failure>) {
        let readme = answer.as_ref().ok().and_then(|listing| {
            listing.entries.iter().find(|entry| {
                entry.kind == Kind::File && entry.name.eq_ignore_ascii_case("README.md")
            })
        });
        let place = self.trail.last_mut().expect("the linked root stays open");
        if let Some(readme) = readme.filter(|_| self.file.is_none()) {
            if place.cursor.is_none() {
                place.cursor = Some(readme.name.clone());
            }
            self.file = folder_child(&place.path, &readme.name);
        }
        self.answer = Some(answer);
    }

    pub fn columns(&self, width: f32) -> Columns {
        if width < TWO_COLUMNS && self.focused_file && self.file.is_some() {
            Columns::File
        } else if width >= TWO_COLUMNS && self.answer.as_ref().is_some_and(Result::is_ok) {
            Columns::Both
        } else {
            Columns::List
        }
    }

    pub fn step(&mut self, down: bool) -> Option<usize> {
        let last = self.listing()?.entries.len().checked_sub(1)?;
        let next = match self.cursor() {
            Some(at) if down => (at + 1).min(last),
            Some(at) => at.saturating_sub(1),
            None if down => 0,
            None => last,
        };
        self.remember(next);
        Some(next)
    }

    fn remember(&mut self, at: usize) {
        let picked = self.listing().and_then(|listing| listing.entries.get(at));
        if let Some(entry) = picked {
            let name = entry.name.clone();
            self.trail
                .last_mut()
                .expect("the linked root stays open")
                .cursor = Some(name);
        }
    }

    pub fn open(&mut self, at: usize) -> Option<Open> {
        let entry = self.listing()?.entries.get(at)?;
        let path = folder_child(self.path(), &entry.name)?;
        let is_folder = entry.kind == Kind::Folder;
        self.remember(at);
        if is_folder {
            self.trail.push(Place { path, cursor: None });
            self.arrived();
            Some(Open::Folder)
        } else {
            self.file = Some(path.clone());
            self.focused_file = true;
            Some(Open::File(path))
        }
    }

    pub fn back_target(&self, width: f32) -> Back {
        if self.columns(width) == Columns::File {
            Back::List
        } else if self.trail.len() > 1 {
            Back::Parent
        } else {
            Back::Nowhere
        }
    }

    pub fn back(&mut self, width: f32) -> Back {
        let target = self.back_target(width);
        match target {
            Back::Nowhere => {}
            Back::List => self.focused_file = false,
            Back::Parent => {
                self.trail.pop();
                self.arrived();
            }
        }
        target
    }

    /// A listed folder may have been replaced by a file after its parent was read.
    pub fn replaced_by_file(&mut self) -> Option<String> {
        if self.trail.len() == 1 {
            return None;
        }
        let path = self.trail.pop()?.path;
        self.arrived();
        self.file = Some(path.clone());
        self.focused_file = true;
        Some(path)
    }

    fn arrived(&mut self) {
        self.answer = None;
        self.file = None;
        self.focused_file = false;
    }
}

#[cfg(test)]
mod tests;
