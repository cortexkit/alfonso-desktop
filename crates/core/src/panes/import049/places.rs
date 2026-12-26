//! Where the chats and the memories of an old folder go, when that folder
//! can't be a project here as it stands: it is gone, its drive isn't
//! connected, or it is a worktree or a subfolder of a project whose memories
//! stand under another folder. One old project becomes one project here,
//! unless the person says otherwise.
//!
//! The chats' page lists the folders as the old store has them, each such one
//! with a menu in its heading ([`Going`]). The pages after it show the
//! projects the chats go into. So there are two lists of [`Group`]s: the
//! folders ([`folders`]), and the projects, which [`bring`] tells what comes
//! into them from elsewhere.
//!
//! Prefrontal brings a project's memories by its own folder. Those of a folder
//! that is no part of the project come by the old project's id, where both
//! Prefrontal and Magic Context take one ([`offered`]).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use subc_client_rs::CatalogList;

use crate::paths::same;
use crate::wire::import_run::OLD_PROJECTS;
use crate::wire::mc_import::projects::{Counts, Projects};
use crate::wire::mc_import::{Scan, StoreState};

use super::chats::{Group, GroupKey, Picks, empty_group, key};
use super::memories::{Memories, Tick};
use super::{ChatRef, Known, counts, declares, folder_name, folder_words};

pub const GONE: &str = "This folder isn\u{2019}t there any more";
pub const NOT_FOUND: &str = "Its folder wasn\u{2019}t found";
pub const UNPLUGGED: &str = "This folder is on a drive that isn\u{2019}t connected";
/// Beside the menu of a folder, before its choice.
pub const CHATS_GO: &str = "Its chats go into:";
pub const OR_CHATS_GO: &str = "or put its chats into:";
/// The same for a folder that no chat is listed for.
pub const MEMORIES_GO: &str = "Its memories go into:";
pub const CHOOSE: &str = "Choose\u{2026}";
pub const CHOOSE_FOLDER: &str = "Choose a folder\u{2026}";
/// On top of the menu of a folder that is there.
pub const OWN: &str = "A project of its own";
/// On the chats and the memories of a folder that waits for the choice.
pub const FIRST: &str = "Choose where these chats go first.";
pub const CONNECT_FIRST: &str =
    "Connect the drive and scan again, or choose where these chats go first.";
pub const MEMORIES_FIRST: &str = "Choose where these memories go first.";
/// In the place of the memories that can't be brought into another project.
pub const LATER: &str =
    "What its agents remembered can\u{2019}t come along yet. Import again after the next update.";
/// The heading of an old project for which no folder is known.
const NO_FOLDER: &str = "An old project";
/// The code of a chat whose folder waits for the person's choice.
const WAITS: &str = "alfonso_waits_for_a_folder";
/// The same where the folder may come back with its drive.
const WAITS_FOR_DRIVE: &str = "alfonso_waits_for_a_drive";

/// What a chat that waits for the person's choice says, by its `code`; none
/// for any other chat.
pub(super) fn waiting_words(code: &str) -> Option<&'static str> {
    match code {
        WAITS => Some(FIRST),
        WAITS_FOR_DRIVE => Some(CONNECT_FIRST),
        _ => None,
    }
}

/// How many old projects one project takes.
pub const MOST: usize = 200;

/// Whether an import can bring an old project's memories by its id: both
/// modules in `catalog` have to declare that they take one.
pub fn offered(catalog: &CatalogList) -> bool {
    declares(catalog, crate::wire::is_prefrontal, OLD_PROJECTS)
        && declares(catalog, |id| id == "magic-context", OLD_PROJECTS)
}

/// What the person said of an old folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Its chats and memories go into this folder's project.
    Into(String),
    Own,
}

/// Their choices, by the old folder, or by the old project's id where it has
/// no known folder.
pub type Choices = BTreeMap<String, Choice>;

/// How an old folder stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    Gone,
    /// On a drive that isn't connected.
    Unplugged,
    /// It is there, beside the main folder of its old project.
    There,
    /// The old project's folder isn't known, or nobody can tell.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    stands: Stands,
    /// The folder of the old project that exists.
    home: Option<String>,
    /// Where its chats go; none while the person has to say, or for a project
    /// of its own.
    into: Option<String>,
}

impl Place {
    fn waits(&self) -> bool {
        self.into.is_none() && self.stands != Stands::There
    }
}

fn trimmed(folder: &str) -> &str {
    folder.trim_end_matches(['/', '\\'])
}

/// The old folders whose chats don't simply stay where they are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places(BTreeMap<String, Place>);

impl Places {
    /// Reads them from the chats' folders in `scan` and from what Magic
    /// Context says of the old projects, with the person's `choices`. A folder
    /// inside a project that the registry lists needs no choice: its chats
    /// work in that project.
    pub fn read(scan: &Scan, read: Option<&Projects>, known: &Known, choices: &Choices) -> Self {
        let mut places = BTreeMap::new();
        let mut stands: HashMap<&str, (Stands, Option<&str>)> = HashMap::new();
        let read = read.filter(|read| read.store.state == StoreState::Plugin);
        for project in read.iter().flat_map(|read| &read.projects) {
            for folder in &project.folders.all {
                let how = how(&project.folders, folder);
                let how = if how == Stands::Unknown {
                    Stands::There
                } else {
                    how
                };
                stands
                    .entry(trimmed(folder))
                    .or_insert((how, Some(trimmed(&project.folder))));
            }
        }
        for project in read
            .iter()
            .filter_map(|read| read.projects_without_folder.as_ref())
            .flatten()
        {
            for folder in &project.folders.all {
                stands
                    .entry(trimmed(folder))
                    .or_insert((how(&project.folders, folder), None));
            }
        }
        for chat in &scan.chats {
            let folder = trimmed(&chat.folder);
            if places.contains_key(folder) || known.project_of(folder).is_some() {
                continue;
            }
            let choice = choices.get(folder);
            let (stands, home) = match stands.get(folder) {
                Some((Stands::Unknown, _)) | None => match choice {
                    // Only the look at the folder itself showed that it's gone.
                    Some(_) => (Stands::Gone, None),
                    None => continue,
                },
                // The old project's main folder. A choice for it was made after
                // it turned out to be gone.
                Some((Stands::There, Some(home))) if same(home, folder) => match choice {
                    Some(_) => (Stands::Gone, None),
                    None => continue,
                },
                Some((stands, home)) => (*stands, home.map(str::to_owned)),
            };
            let into = match choice {
                Some(Choice::Into(folder)) => Some(folder.clone()),
                Some(Choice::Own) => None,
                None if stands == Stands::Unplugged => None,
                None => home.clone(),
            };
            places.insert(folder.to_owned(), Place { stands, home, into });
        }
        Self(places)
    }

    /// Sends what goes into `old` on into `into`, with the chats of `old`
    /// itself, on a page after the chats'. Returns the old folders that this
    /// is a choice for.
    pub fn send_on(&mut self, old: &str, into: &str) -> Vec<String> {
        let old = trimmed(old);
        self.0.entry(old.to_owned()).or_insert(Place {
            stands: Stands::Gone,
            home: None,
            into: None,
        });
        let mut sent = Vec::new();
        for (folder, place) in &mut self.0 {
            if folder == old || place.into.as_deref().is_some_and(|one| trimmed(one) == old) {
                place.into = Some(into.to_owned());
                sent.push(folder.clone());
            }
        }
        sent
    }

    fn of(&self, folder: &str) -> Option<&Place> {
        self.0.get(trimmed(folder))
    }

    /// `scan` with the chats that wait for a choice marked as ones that can't
    /// be picked.
    pub fn marked<'a>(&self, scan: Cow<'a, Scan>) -> Cow<'a, Scan> {
        if !self.0.values().any(Place::waits) {
            return scan;
        }
        let mut scan = scan.into_owned();
        for chat in &mut scan.chats {
            let place = self.of(&chat.folder).filter(|place| place.waits());
            if let Some(place) = place
                && super::found::off(chat).is_none()
            {
                chat.importable = false;
                let drive = place.stands == Stands::Unplugged;
                chat.code = Some(if drive { WAITS_FOR_DRIVE } else { WAITS }.to_owned());
            }
        }
        Cow::Owned(scan)
    }

    /// `scan` with each chat in the folder it goes into.
    pub fn placed<'a>(&self, scan: Cow<'a, Scan>) -> Cow<'a, Scan> {
        if self.0.values().all(|place| place.into.is_none()) {
            return scan;
        }
        let mut scan = scan.into_owned();
        for chat in &mut scan.chats {
            if let Some(into) = self.of(&chat.folder).and_then(|place| place.into.clone()) {
                chat.folder = into;
            }
        }
        Cow::Owned(scan)
    }
}

fn how(folders: &crate::wire::mc_import::projects::Folders, folder: &String) -> Stands {
    if folders.missing.contains(folder) {
        Stands::Gone
    } else if folders.unreachable.contains(folder) {
        Stands::Unplugged
    } else {
        Stands::Unknown
    }
}

/// What a folder's heading says beside its menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Going {
    pub stands: Stands,
    /// The folder it goes into, and that project's name.
    pub into: Option<(String, String)>,
    /// The folder of its old project that exists.
    home: Option<String>,
}

impl Going {
    fn new(place: Place, known: &Known) -> Self {
        Self {
            stands: place.stands,
            into: place.into.map(|folder| {
                let name = name_of(&folder, known);
                (folder, name)
            }),
            home: place.home,
        }
    }

    fn name(&self) -> Option<&str> {
        self.into.as_ref().map(|(_, name)| name.as_str())
    }
}

/// The name of the project that `folder` belongs to, or gets.
fn name_of(folder: &str, known: &Known) -> String {
    known
        .project_of(folder)
        .map_or_else(|| folder_name(folder), |project| project.name.clone())
}

impl Group<'_> {
    /// What a heading with a menu says beside the folder.
    pub fn going_words(&self) -> Option<String> {
        let going = self.going.as_ref()?;
        Some(match (going.stands, going.name()) {
            (Stands::Gone, None) => GONE.into(),
            (Stands::Unknown, None) => NOT_FOUND.into(),
            (Stands::Unplugged, None) => UNPLUGGED.into(),
            (Stands::There, None) => self.says(),
            (Stands::Gone, Some(name)) => format!("gone, goes into {name}"),
            (Stands::Unplugged, Some(name)) => format!("not connected, goes into {name}"),
            (Stands::There | Stands::Unknown, Some(name)) => format!("goes into {name}"),
        })
    }

    /// The words before the menu, and on it.
    pub fn menu_words(&self) -> Option<(&'static str, String)> {
        let going = self.going.as_ref()?;
        let before = match going.stands {
            _ if self.chats.is_empty() => MEMORIES_GO,
            Stands::Unplugged if going.into.is_none() => OR_CHATS_GO,
            _ => CHATS_GO,
        };
        let shown = match going.name() {
            Some(name) => name.to_owned(),
            None if going.stands == Stands::There => OWN.into(),
            None => CHOOSE.into(),
        };
        Some((before, shown))
    }
}

/// One line of a folder's menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub choice: Choice,
    pub name: String,
    /// The project's folder, as the person reads it.
    pub under: Option<String>,
    pub on: bool,
}

/// The menu of `group`: a project of its own where its folder is there, the
/// project it goes into while that is still to come, then every project of
/// the registry that has a folder, by name.
pub fn menu(group: &Group, known: &Known) -> Vec<Entry> {
    let Some(going) = &group.going else {
        return Vec::new();
    };
    let into = going.into.as_ref().map(|(folder, _)| folder.as_str());
    let home = known.home.as_deref();
    let entry = |folder: &str, name: String, on: bool| Entry {
        choice: Choice::Into(folder.to_owned()),
        name,
        under: Some(folder_words(folder, home)),
        on,
    };
    let mut entries = Vec::new();
    if going.stands == Stands::There {
        entries.push(Entry {
            choice: Choice::Own,
            name: OWN.into(),
            under: None,
            on: into.is_none(),
        });
    }
    let mut new: Vec<&str> = Vec::new();
    for folder in going.home.as_deref().into_iter().chain(into) {
        if known.project_of(folder).is_none() && !new.iter().any(|one| same(one, folder)) {
            new.push(folder);
        }
    }
    for folder in new {
        let on = into.is_some_and(|into| same(into, folder));
        entries.push(entry(folder, folder_name(folder), on));
    }
    let picked = into.and_then(|into| known.project_of(into));
    let mut projects: Vec<_> = known
        .projects
        .iter()
        .filter_map(|project| Some((project, project.roots.first()?)))
        .collect();
    projects.sort_by_key(|(project, _)| (project.name.to_lowercase(), project.id.clone()));
    entries.extend(projects.into_iter().map(|(project, root)| {
        let on = picked.is_some_and(|picked| picked.id == project.id);
        entry(root, project.name.clone(), on)
    }));
    entries
}

/// An old project whose memories come into a project by its id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Old {
    pub id: String,
    pub counts: Counts,
    /// Its folder, as the person reads it; none where none is known.
    pub from: Option<String>,
    into: String,
}

/// The chats' page: its folders, and what they bring into other projects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folders<'a> {
    pub groups: Vec<Group<'a>>,
    olds: Vec<Old>,
    /// The folders whose new chats leave their memories behind.
    left: Vec<String>,
}

/// Tells `groups`, the folders of the chats with their rows for the memories,
/// where they go. `by_id` is whether an old project's memories can come by its
/// id ([`offered`]), and `rows` whether a project can come without a chat.
pub fn folders<'a>(
    mut groups: Vec<Group<'a>>,
    places: &Places,
    read: Option<&Projects>,
    known: &'a Known,
    choices: &Choices,
    picks: &Picks,
    (by_id, rows): (bool, bool),
) -> Folders<'a> {
    for group in &mut groups {
        if let GroupKey::Folder(folder) = &group.key
            && let Some(place) = places.of(folder)
        {
            group.going = Some(Going::new(place.clone(), known));
            // Its own row would bring nothing: no project is made for it.
            if place.stands != Stands::There || place.into.is_some() {
                group.memories = None;
            }
        }
    }
    let read = read.filter(|read| read.store.state == StoreState::Plugin);
    let mut found = Folders {
        groups,
        ..Folders::default()
    };
    match read {
        Some(read) => {
            found.beside_their_home(read, known, picks, by_id);
            found.without_folder(read, known, choices, picks, (by_id, rows));
            found.not_listed(read);
        }
        None => {
            for group in &mut found.groups {
                if let Some((into, _)) = group.going.as_ref().and_then(|one| one.into.as_ref()) {
                    found.left.push(into.clone());
                    group.note = rows.then(|| LATER.to_owned());
                }
            }
        }
    }
    // Nothing of it can come, so there is nothing to choose for it.
    for group in &mut found.groups {
        if group.memories.is_none()
            && group.nothing_to_pick()
            && let Some(going) = group.going.take()
            && going.stands == Stands::There
        {
            group.note = None;
        }
    }
    found
}

/// "812 memories and 14 notes".
fn how_many(counts: Counts) -> String {
    counts::row_words(counts).replace(", ", " and ")
}

/// "Both projects get the 812 memories and 14 notes."
pub fn both_words(counts: Counts) -> String {
    format!("Both projects get the {}.", how_many(counts))
}

impl<'a> Folders<'a> {
    /// Where the group of each folder stands that has a menu.
    fn places(&self) -> HashMap<String, usize> {
        let menus = self.groups.iter().enumerate();
        menus
            .filter(|(_, group)| group.going.is_some())
            .map(|(at, group)| (group.path.clone(), at))
            .collect()
    }

    /// The other folders of an old project whose main folder exists. Their
    /// memories come with that folder, by which Prefrontal finds them. A
    /// folder that goes into another project brings them there by id, which
    /// one project alone can name.
    fn beside_their_home(&mut self, read: &Projects, known: &Known, picks: &Picks, by_id: bool) {
        let places = self.places();
        for project in &read.projects {
            if project.counts == Counts::default() {
                continue;
            }
            let home = empty_group(&project.folder, known).key;
            let mut away = Vec::new();
            for folder in &project.folders.all {
                let Some(&at) = places.get(trimmed(folder)) else {
                    continue;
                };
                let group = &mut self.groups[at];
                let Some(going) = &group.going else { continue };
                match &going.into {
                    None if going.stands == Stands::There => {
                        group.note = Some(both_words(project.counts));
                    }
                    Some((into, _)) if empty_group(into, known).key != home => away.push(at),
                    _ => {}
                }
            }
            let picked = |at: &usize| !self.groups[*at].picked(picks).is_empty();
            let Some(first) = away.iter().copied().find(picked).or(away.first().copied()) else {
                continue;
            };
            let from = self.groups[first].folder.clone();
            for at in away {
                let on = !self.groups[at].picked(picks).is_empty();
                let group = &mut self.groups[at];
                let (into, name) = group
                    .going
                    .as_ref()
                    .and_then(|going| going.into.clone())
                    .expect("a folder that goes elsewhere");
                group.elsewhere = None;
                group.note = Some(match &project.id {
                    Some(id) if by_id && at == first => {
                        if on {
                            self.olds.push(Old {
                                id: id.clone(),
                                counts: project.counts,
                                from: Some(from.clone()),
                                into,
                            });
                        }
                        format!("Its {} go into {name}, too.", how_many(project.counts))
                    }
                    Some(_) if by_id => counts::elsewhere_words(&from),
                    _ => {
                        self.left.push(into);
                        LATER.to_owned()
                    }
                });
            }
        }
    }

    /// The folders that Magic Context names in no old project. Nothing can
    /// bring what may be remembered there, so nothing says that it comes.
    fn not_listed(&mut self, read: &Projects) {
        let without = read.projects_without_folder.iter().flatten();
        let listed: BTreeSet<&str> = read
            .projects
            .iter()
            .map(|project| &project.folders)
            .chain(without.map(|project| &project.folders))
            .flat_map(|folders| folders.all.iter().map(|folder| trimmed(folder)))
            .collect();
        for group in &self.groups {
            if let Some((into, _)) = group.going.as_ref().and_then(|one| one.into.as_ref())
                && !group.chats.is_empty()
                && !listed.contains(group.path.as_str())
            {
                self.left.push(into.clone());
            }
        }
    }

    /// Whether a chat that ran in a folder of `project` is picked.
    fn any_picked(
        &self,
        project: &crate::wire::mc_import::projects::WithoutFolder,
        picks: &Picks,
    ) -> bool {
        let folders = &project.folders.all;
        let mut chats = self.groups.iter().flat_map(|group| group.picked(picks));
        !folders.is_empty() && chats.any(|chat| folders.contains(&chat.folder))
    }

    /// The old projects none of whose folders was found. The memories have a
    /// row under the first of their folders that chats are listed for, or in a
    /// group of their own.
    fn without_folder(
        &mut self,
        read: &Projects,
        known: &'a Known,
        choices: &Choices,
        picks: &Picks,
        (by_id, rows): (bool, bool),
    ) {
        let places = self.places();
        for project in read.projects_without_folder.iter().flatten() {
            if project.counts == Counts::default() {
                continue;
            }
            let ats: Vec<usize> = project
                .folders
                .all
                .iter()
                .filter_map(|folder| places.get(trimmed(folder)).copied())
                .collect();
            if !by_id || !rows {
                for at in ats {
                    let group = &mut self.groups[at];
                    group.note = rows.then(|| LATER.to_owned());
                    if let Some((into, _)) = group.going.as_ref().and_then(|one| one.into.as_ref())
                    {
                        self.left.push(into.clone());
                    }
                }
                continue;
            }
            // Whoever says where they go wants them. In a project that holds
            // the old folder, they come with the chats of that folder.
            let (first, wanted) = match ats.iter().min() {
                Some(first) => (*first, true),
                None => {
                    let group = alone(project, known, choices);
                    let wanted =
                        choices.contains_key(&group.path) || self.any_picked(project, picks);
                    self.groups.push(group);
                    (self.groups.len() - 1, wanted)
                }
            };
            let from = self.groups[first].folder.clone();
            for at in ats.into_iter().filter(|at| *at != first) {
                self.groups[at].note = Some(counts::elsewhere_words(&from));
            }
            let group = &mut self.groups[first];
            let into = group.going.as_ref().and_then(|going| going.into.clone());
            group.memories = Some(Memories {
                counts: Some(project.counts),
                first: wanted,
                waits: into.is_none(),
            });
            if let Some((into, _)) = into
                && matches!(group.tick(picks), Some(Tick::WithChats | Tick::On))
            {
                self.olds.push(Old {
                    id: project.id.clone(),
                    counts: project.counts,
                    from: (!project.folders.all.is_empty()).then_some(from),
                    into,
                });
            }
        }
    }
}

/// The group of an old project that no chat is listed for, or whose chats are
/// listed under the project that holds their folder.
fn alone<'a>(
    project: &crate::wire::mc_import::projects::WithoutFolder,
    known: &'a Known,
    choices: &Choices,
) -> Group<'a> {
    let folder = project.folders.all.first();
    // Its key is only compared, so an id serves where no folder is known.
    let path = folder.map_or(project.id.as_str(), |folder| trimmed(folder));
    let stands = folder.map_or(Stands::Unknown, |folder| how(&project.folders, folder));
    let into = match choices.get(path) {
        Some(Choice::Into(folder)) => Some(folder.clone()),
        _ => known
            .project_of(path)
            .and_then(|project| project.root_of(path))
            // A project of the gone folder itself has none to bring them into.
            .filter(|root| !same(root, path))
            .map(str::to_owned),
    };
    let place = Place {
        stands,
        home: None,
        into,
    };
    Group {
        key: GroupKey::Folder(path.to_owned()),
        folder: folder.map_or_else(
            || NO_FOLDER.to_owned(),
            |folder| folder_words(folder, known.home.as_deref()),
        ),
        path: path.to_owned(),
        project: None,
        going: Some(Going::new(place, known)),
        ..empty_group(path, known)
    }
}

/// Tells `groups`, the projects the chats go into, what comes into them from
/// the old `folders`, with a new group for a project that gets nothing else.
/// `scan` has the chats in their old folders.
pub fn bring<'a>(
    groups: &mut Vec<Group<'a>>,
    folders: &Folders<'_>,
    places: &Places,
    scan: &Scan,
    known: &'a Known,
) {
    let mut from: BTreeMap<ChatRef, String> = BTreeMap::new();
    for chat in &scan.chats {
        if places
            .of(&chat.folder)
            .is_some_and(|place| place.into.is_some())
        {
            from.insert(
                key(chat),
                folder_words(trimmed(&chat.folder), known.home.as_deref()),
            );
        }
    }
    for old in &folders.olds {
        let new = empty_group(&old.into, known);
        let at = groups.iter().position(|group| group.key == new.key);
        let at = at.unwrap_or_else(|| {
            groups.push(new);
            groups.len() - 1
        });
        groups[at].olds.push(old.clone());
    }
    let left: Vec<GroupKey> = folders
        .left
        .iter()
        .map(|folder| empty_group(folder, known).key)
        .collect();
    for group in groups {
        group.left = left.contains(&group.key);
        for chat in &group.chats {
            if let Some(folder) = from.remove(&key(chat)) {
                group.from.insert(key(chat), folder);
            }
        }
    }
}

impl Group<'_> {
    /// The folder that `chat` comes from, when it is another than the
    /// project's: "from ~/old/garden".
    pub fn chat_from(&self, chat: &ChatRef) -> Option<String> {
        self.from.get(chat).map(|folder| format!("from {folder}"))
    }

    /// Whether every chat of it comes from another folder.
    pub(super) fn all_from_elsewhere(&self) -> bool {
        !self.chats.is_empty() && self.from.len() == self.chats.len()
    }

    /// "Its chats come from ~/old/garden.", where all of them do, or the same
    /// of its memories.
    pub fn from_words(&self) -> Option<String> {
        let (what, mut folders): (_, Vec<&str>) = if self.chats.is_empty() {
            let folders = self.olds.iter().filter_map(|old| old.from.as_deref());
            ("memories", folders.collect())
        } else {
            let all = self.all_from_elsewhere();
            let folders = self.from.values().map(String::as_str);
            ("chats", folders.filter(|_| all).collect())
        };
        folders.sort_unstable();
        folders.dedup();
        (!folders.is_empty()).then(|| format!("Its {what} come from {}.", folders.join(" and ")))
    }

    /// What comes into it by an old project's id: "the 40 memories and 2 notes
    /// of ~/old/garden".
    pub(super) fn olds_words(&self) -> Option<String> {
        let olds: Vec<String> = self
            .olds
            .iter()
            .map(|old| {
                let from = old.from.as_deref().unwrap_or("an old project");
                format!("the {} of {from}", how_many(old.counts))
            })
            .collect();
        (!olds.is_empty()).then(|| olds.join(" and "))
    }
}
