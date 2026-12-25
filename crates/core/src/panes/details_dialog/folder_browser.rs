//! The folder browser a paired computer's folders are looked through: what
//! it shows, what it reads next, which reply still belongs to it, and where
//! the highlight and a typed name stand. It belongs to no dialog. Whatever
//! holds it names the computer, decides when it may read and move, puts a
//! row of its own before the computer's places when it has one, and decides
//! what is done with the folder it shows.
//!
//! The browser opens on the computer's first page (its home folder and
//! drives) and reads a folder when the person opens it, one page at a time,
//! reading on with the computer's cursor until the folder is complete.
//! Every path is the computer's own text: it is shown, compared byte for
//! byte and sent back as it came, never split or joined here, so a Windows
//! computer reads right from a Unix viewer and the other way round. The
//! highlighted row is only where the keys are; the folder the browser
//! shows is the open one, and only once the computer has listed all of it.
//!
//! Each read gets a number, and only the answer to the read on its way
//! lands; one for a folder since left, or for a page since replaced, is
//! dropped. A cursor the computer no longer takes restarts the folder once,
//! from its first page, never mixing the two lists; a cursor that repeats,
//! or a page that promises more but lists no folder not already read,
//! stops the reading with what was read so far, which is never taken for
//! the whole folder.
//!
//! A computer that refuses a read as no longer shared, or a holder that
//! stops the browser, leaves it reading and opening nothing more, even when
//! access comes back.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::visible_text::{folder, spoken};
use crate::wire::folder_browse::{self as wire, Failure, Folder, Named, Page, Place, PlaceKind};

/// The open folder's full path under the list.
pub fn open_folder(path: &str) -> String {
    format!("Open folder:  {}", folder(path))
}

/// The row of a workspace folder, beside its name.
pub const WORKSPACE: &str = "Workspace folder";
/// A folder that is one of the project's already, beside its name.
pub const ALREADY: &str = "Already added";
/// An opened folder the computer lists no subfolders in.
pub const EMPTY: &str = "No folders inside";
/// The key hints: the arrows move, open and go up.
pub const FOLDER_HINT: &str = "Folder";
pub const OPEN_HINT: &str = "Open";
pub const UP_HINT: &str = "Up";

/// While the computer hasn't answered for the folder.
pub fn reading(computer: &str) -> String {
    format!("Reading folders on {computer}\u{2026}")
}

/// The computer refuses to list the folder.
pub fn denied(computer: &str) -> String {
    format!("{computer} doesn\u{2019}t allow access to this folder.")
}

/// The first page couldn't be read.
pub fn places_failed(computer: &str) -> String {
    format!("Couldn\u{2019}t load folders from {computer}.")
}

/// A folder couldn't be read, or not all of it.
pub fn folder_failed(computer: &str) -> String {
    format!("Couldn\u{2019}t load this folder from {computer}.")
}

/// How long after a typed letter the next one still adds to the name
/// being typed, rather than starting another.
pub const TYPE_PAUSE: Duration = Duration::from_secs(1);

/// What a row is, for the words beside its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A workspace folder the holder of the browser puts first.
    Workspace,
    Home,
    /// A drive, by the computer's label.
    Drive(String),
    /// A place of a kind this app doesn't know, by the computer's label.
    Place(String),
    Folder,
    /// A link, by the canonical path it leads to.
    Link(String),
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    /// The row's own path, which tells it from every other row.
    pub path: String,
    /// What opening it reads: its own path, or a link's destination.
    pub opens: String,
    /// The name of the folder it opens, before the computer answers for it.
    pub opens_name: String,
    pub kind: Kind,
}

impl Row {
    /// The words beside the name. A folder among `roots`, the folders the
    /// project has already, says so; a link says where it leads.
    pub fn detail(&self, roots: &[String]) -> Option<String> {
        match &self.kind {
            Kind::Workspace => Some(WORKSPACE.into()),
            Kind::Home => Some(folder(&self.path)),
            Kind::Drive(label) | Kind::Place(label) => Some(label.clone()),
            Kind::Folder if roots.contains(&self.path) => Some(ALREADY.into()),
            Kind::Folder => None,
            Kind::Link(target) => Some(format!("\u{2192} {}", folder(target))),
        }
    }

    /// What the row says to assistive technology.
    pub fn spoken(&self, roots: &[String]) -> String {
        let name = folder(&self.name);
        match self.detail(roots) {
            Some(detail) => spoken(&format!("{name}, {detail}")),
            None => spoken(&name),
        }
    }

    fn place(place: &Place) -> Self {
        let (name, kind) = match place.kind {
            PlaceKind::Home => (place.label.clone(), Kind::Home),
            // A drive's path is its name; the computer's label goes beside it.
            PlaceKind::Drive => (place.path.clone(), Kind::Drive(place.label.clone())),
            PlaceKind::Other => (place.path.clone(), Kind::Place(place.label.clone())),
        };
        Self {
            opens_name: name.clone(),
            name,
            path: place.path.clone(),
            opens: place.path.clone(),
            kind,
        }
    }

    fn folder(folder: &Folder) -> Self {
        match &folder.link_target {
            Some(target) => Self {
                name: folder.name.clone(),
                path: folder.path.clone(),
                opens: target.path.clone(),
                opens_name: target.name.clone(),
                kind: Kind::Link(target.path.clone()),
            },
            None => Self {
                name: folder.name.clone(),
                path: folder.path.clone(),
                opens: folder.path.clone(),
                opens_name: folder.name.clone(),
                kind: Kind::Folder,
            },
        }
    }
}

/// A read of the first page or of a folder, as the browser holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Load<T> {
    /// It waits to be sent.
    Due,
    /// It is on its way.
    Reading,
    Read(T),
    Failed(Failure),
}

/// The folder read so far: the computer's own name, canonical path and the
/// folders above it, from its first page, and the subfolders of every page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub path: String,
    pub parents: Vec<Named>,
    pub folders: Vec<Folder>,
    /// Where each listed folder's path stands in `folders`, so a page is
    /// told apart from what was read before, and a highlighted row found,
    /// without going through every row.
    index: HashMap<String, usize>,
    /// The cursor of the next page; none once the folder is complete.
    cursor: Option<String>,
    /// Every cursor this folder gave, so one that comes back stops it.
    cursors: Vec<String>,
}

/// How far the open folder's reading has got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
    /// Its first page waits to be sent, or is on its way.
    First,
    /// Its next page waits to be sent, or is on its way.
    More,
    /// The computer listed all of it.
    Complete,
    /// The reading stopped: whatever was read stays, never as the whole.
    Failed(Failure),
}

/// An opened folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    /// The path asked for, as the row or crumb gave it.
    pub asked: String,
    /// The crumbs to show before the computer answers: the trail the
    /// folder was opened from, ending with its name as the row gave it.
    pending: Vec<Named>,
    /// Boxed: a long folder's listing and its index of paths would make
    /// every view as large as the biggest.
    pub listed: Option<Box<Listed>>,
    pub reading: Reading,
    /// It was read again from its first page after a cursor the computer
    /// no longer took; a second one stops it.
    restarted: bool,
}

/// What the browser shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    /// The first page.
    Places(Load<Vec<Place>>),
    Folder(Open),
}

/// The read on its way: its number and what it asked.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Asked {
    request: u64,
    /// The view it was asked for, by its visit.
    visit: u64,
    cursor: Option<String>,
}

/// The browser. Where a method takes `lead`, that is the row its holder
/// puts before the computer's places on the first page, when it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Browser {
    view: View,
    /// Counts every view shown, so a press or an answer made for one is
    /// told from one made for any other, even of the same folder.
    visit: u64,
    /// The number of the last read sent.
    requests: u64,
    asked: Option<Asked>,
    /// The highlighted row, by its path.
    highlight: Option<String>,
    /// The name being typed, and when its last letter came.
    typed: Option<(String, Instant)>,
    /// A typed name no row read so far matched, still waiting for the
    /// folder's later pages; any other action of the person's drops it.
    seeking: Option<String>,
    /// The computer refused a read as no longer shared.
    lost: bool,
    /// The holder stopped the browser: it reads and moves no more.
    stopped: bool,
}

impl Default for Browser {
    /// A browser just opened: its first page waits to be read.
    fn default() -> Self {
        Self {
            view: View::Places(Load::Due),
            visit: 1,
            requests: 0,
            asked: None,
            highlight: None,
            typed: None,
            seeking: None,
            lost: false,
            stopped: false,
        }
    }
}

impl Browser {
    pub fn view(&self) -> &View {
        &self.view
    }

    /// The view's number: a press drawn for one counts only while it shows.
    pub fn visit(&self) -> u64 {
        self.visit
    }

    pub fn highlight(&self) -> Option<&str> {
        self.highlight.as_deref()
    }

    /// The computer refused a read as no longer shared.
    pub fn lost(&self) -> bool {
        self.lost
    }

    /// The read the browser needs next; none while one is on its way, or
    /// when nothing waits.
    pub fn due(&self) -> Option<wire::Request> {
        if self.asked.is_some() || self.lost || self.stopped {
            return None;
        }
        match &self.view {
            View::Places(Load::Due) => Some(wire::places()),
            View::Places(_) => None,
            View::Folder(opened) => match (&opened.reading, &opened.listed) {
                (Reading::First, None) => Some(wire::folder(&opened.asked)),
                (Reading::More, Some(listed)) => listed
                    .cursor
                    .as_deref()
                    .map(|cursor| wire::more(&listed.path, cursor)),
                _ => None,
            },
        }
    }

    /// The read the browser needs next is on its way: the number its
    /// answer must bring back, and the request.
    pub fn start(&mut self) -> Option<(u64, wire::Request)> {
        let request = self.due()?;
        self.requests += 1;
        self.asked = Some(Asked {
            request: self.requests,
            visit: self.visit,
            cursor: request.cursor().map(str::to_owned),
        });
        if let View::Places(load) = &mut self.view {
            *load = Load::Reading;
        }
        Some((self.requests, request))
    }

    /// Takes the read numbered `request` off its way, when it is the one on
    /// its way for the view shown now.
    fn answered(&mut self, request: u64) -> Option<Asked> {
        self.asked
            .take_if(|asked| asked.request == request && asked.visit == self.visit)
    }

    /// The answer to the first page's read numbered `request`. Returns
    /// whether it landed.
    pub fn finish_places(&mut self, request: u64, result: Result<Vec<Place>, Failure>) -> bool {
        if !matches!(self.view, View::Places(Load::Reading)) || self.answered(request).is_none() {
            return false;
        }
        if result == Err(Failure::NotShared) {
            self.lost = true;
        }
        self.view = View::Places(result.map_or_else(Load::Failed, Load::Read));
        true
    }

    /// The answer to the folder read numbered `request`. Returns whether
    /// the highlight moved with it, to a row a typed name was seeking, as
    /// `Some(moved)` when it landed.
    pub fn finish_page(&mut self, request: u64, result: Result<Page, Failure>) -> Option<bool> {
        if !matches!(self.view, View::Folder(_)) {
            return None;
        }
        let asked = self.answered(request)?;
        let View::Folder(opened) = &mut self.view else {
            return None;
        };
        if result == Err(Failure::NotShared) {
            self.lost = true;
        }
        match (asked.cursor, result) {
            (None, Ok(page)) => {
                let mut listed = Listed {
                    name: page.name,
                    path: page.path,
                    parents: page.parents,
                    folders: Vec::new(),
                    index: HashMap::new(),
                    cursor: None,
                    cursors: Vec::new(),
                };
                opened.reading = listed.take(page.folders, page.next_cursor);
                opened.listed = Some(Box::new(listed));
            }
            (Some(_), Ok(page)) => {
                let Some(listed) = &mut opened.listed else {
                    return None;
                };
                // A page of another folder, or one whose cursor came
                // before, can't continue this list: what was read stays,
                // short of the whole.
                let repeated = page
                    .next_cursor
                    .as_ref()
                    .is_some_and(|cursor| listed.cursors.contains(cursor));
                opened.reading = if page.path != listed.path || repeated {
                    Reading::Failed(Failure::Unreadable)
                } else {
                    listed.take(page.folders, page.next_cursor)
                };
            }
            (Some(_), Err(Failure::CursorInvalid)) if !opened.restarted => {
                // Read the folder again from its first page, once, rather
                // than add a fresh list to an old one.
                opened.restarted = true;
                opened.listed = None;
                opened.reading = Reading::First;
            }
            (_, Err(failure)) => opened.reading = Reading::Failed(failure),
        }
        Some(self.seek())
    }

    /// Moves the highlight to the first row a still-waiting typed name
    /// matches, when the rows read now have one. Returns whether it moved.
    fn seek(&mut self) -> bool {
        let Some(prefix) = self.seeking.clone() else {
            return false;
        };
        // Only a folder waits for a typed name, so the first page's lead
        // row never matters here.
        let Some(found) = self
            .find_name(None, &prefix)
            .and_then(|index| self.path_at(None, index))
        else {
            return false;
        };
        self.seeking = None;
        self.highlight = Some(found);
        true
    }

    /// Where the row whose path is `path` stands among the rows shown now,
    /// found in a folder without going through its rows.
    pub fn position(&self, lead: Option<&Row>, path: &str) -> Option<usize> {
        match &self.view {
            View::Folder(open) => open.listed.as_ref()?.index.get(path).copied(),
            View::Places(_) => self.rows(lead).iter().position(|row| row.path == path),
        }
    }

    /// The path of the row at `index`, copying nothing else.
    fn path_at(&self, lead: Option<&Row>, index: usize) -> Option<String> {
        match &self.view {
            View::Folder(open) => Some(open.listed.as_ref()?.folders.get(index)?.path.clone()),
            View::Places(_) => self.rows(lead).into_iter().nth(index).map(|row| row.path),
        }
    }

    /// Where the first row whose name starts with the typed `prefix`
    /// stands, reading the names in place.
    fn find_name(&self, lead: Option<&Row>, prefix: &str) -> Option<usize> {
        match &self.view {
            View::Folder(open) => open
                .listed
                .as_ref()?
                .folders
                .iter()
                .position(|folder| starts_with(&folder.name, prefix)),
            View::Places(_) => self
                .rows(lead)
                .iter()
                .position(|row| starts_with(&row.name, prefix)),
        }
    }

    /// The rows shown now: on the first page, `lead` and then the places;
    /// in a folder, its subfolders read so far.
    pub fn rows(&self, lead: Option<&Row>) -> Vec<Row> {
        match &self.view {
            View::Places(Load::Read(places)) => lead
                .cloned()
                .into_iter()
                .chain(places.iter().map(Row::place))
                .collect(),
            View::Places(_) => Vec::new(),
            View::Folder(open) => open
                .listed
                .iter()
                .flat_map(|listed| listed.folders.iter().map(Row::folder))
                .collect(),
        }
    }

    /// How many rows [`Browser::rows`] gives, without making them.
    pub fn row_count(&self, lead: Option<&Row>) -> usize {
        match &self.view {
            View::Folder(open) => open
                .listed
                .as_ref()
                .map_or(0, |listed| listed.folders.len()),
            View::Places(_) => self.rows(lead).len(),
        }
    }

    /// The row at `index` of [`Browser::rows`], made alone, for a long list
    /// that builds only the rows in sight.
    pub fn row_at(&self, lead: Option<&Row>, index: usize) -> Option<Row> {
        match &self.view {
            View::Folder(open) => open.listed.as_ref()?.folders.get(index).map(Row::folder),
            View::Places(_) => self.rows(lead).into_iter().nth(index),
        }
    }

    /// The crumbs after the computer's name: the folders above the open
    /// one, from its drive's root, then the open folder; the trail it was
    /// opened from until the computer answers for it.
    pub fn crumbs(&self) -> Vec<Named> {
        match &self.view {
            View::Places(_) => Vec::new(),
            View::Folder(opened) => match &opened.listed {
                Some(listed) => listed
                    .parents
                    .iter()
                    .cloned()
                    .chain([Named {
                        name: listed.name.clone(),
                        path: listed.path.clone(),
                    }])
                    .collect(),
                None => opened.pending.clone(),
            },
        }
    }

    /// The open folder's path as the browser shows it: the computer's
    /// canonical path once it answered, the path asked for until then.
    pub fn shown_path(&self) -> Option<&str> {
        match &self.view {
            View::Places(_) => None,
            View::Folder(opened) => Some(
                opened
                    .listed
                    .as_ref()
                    .map_or(opened.asked.as_str(), |listed| listed.path.as_str()),
            ),
        }
    }

    /// The open folder the computer has listed all of, by its name and
    /// canonical path: the only folder the browser can be said to show.
    pub fn complete(&self) -> Option<&Listed> {
        match &self.view {
            View::Folder(Open {
                listed: Some(listed),
                reading: Reading::Complete,
                ..
            }) => Some(listed.as_ref()),
            _ => None,
        }
    }

    /// Shows the view `view`: a new visit, with nothing highlighted or
    /// typed, and any read on its way left to be dropped.
    fn show(&mut self, view: View) {
        self.view = view;
        self.visit += 1;
        self.asked = None;
        self.highlight = None;
        self.typed = None;
        self.seeking = None;
    }

    fn open_at(&mut self, path: String, pending: Vec<Named>) {
        self.show(View::Folder(Open {
            asked: path,
            pending,
            listed: None,
            reading: Reading::First,
            restarted: false,
        }));
    }

    /// Whether the person can move about the browser now.
    fn can_move(&self) -> bool {
        !self.lost && !self.stopped
    }

    /// Opens the row whose path is `path` among the rows shown now. Returns
    /// whether it opened.
    pub fn open(&mut self, lead: Option<&Row>, path: &str) -> bool {
        if !self.can_move() {
            return false;
        }
        let Some(row) = self
            .position(lead, path)
            .and_then(|index| self.row_at(lead, index))
        else {
            return false;
        };
        let mut pending = self.crumbs();
        pending.push(Named {
            name: row.opens_name,
            path: row.opens.clone(),
        });
        self.open_at(row.opens, pending);
        true
    }

    /// Opens the highlighted row. Returns whether it opened.
    pub fn open_highlighted(&mut self, lead: Option<&Row>) -> bool {
        match self.highlight.clone() {
            Some(path) => self.open(lead, &path),
            None => false,
        }
    }

    /// Opens the crumb at `index` of [`Browser::crumbs`]; none for the
    /// computer's own, the first page. Returns whether the view changed.
    pub fn open_crumb(&mut self, index: Option<usize>) -> bool {
        if !self.can_move() {
            return false;
        }
        let crumbs = self.crumbs();
        match index {
            None if matches!(self.view, View::Places(_)) => false,
            None => {
                self.show(View::Places(Load::Due));
                true
            }
            Some(index) if index + 1 >= crumbs.len() => false,
            Some(index) => {
                let path = crumbs[index].path.clone();
                self.open_at(path, crumbs[..=index].to_vec());
                true
            }
        }
    }

    /// Goes up a folder: to the one above the open folder, or from a
    /// drive's root to the first page. Returns whether the view changed.
    pub fn up(&mut self) -> bool {
        let crumbs = self.crumbs();
        match crumbs.len() {
            0 => false,
            1 => self.open_crumb(None),
            count => self.open_crumb(Some(count - 2)),
        }
    }

    /// Reads the view again after a read that failed, from the start: a
    /// folder from its first page. Returns whether a read is due again.
    pub fn retry(&mut self) -> bool {
        if !self.can_move() || self.asked.is_some() {
            return false;
        }
        match &mut self.view {
            View::Places(load @ Load::Failed(_)) => *load = Load::Due,
            View::Folder(opened) if matches!(opened.reading, Reading::Failed(_)) => {
                opened.listed = None;
                opened.reading = Reading::First;
                opened.restarted = false;
            }
            _ => return false,
        }
        self.visit += 1;
        true
    }

    /// Moves the highlight `by` rows through the rows shown now, from the
    /// first or the last row when none is highlighted. Returns the row
    /// highlighted now.
    pub fn step(&mut self, lead: Option<&Row>, by: i32) -> Option<&str> {
        self.seeking = None;
        self.typed = None;
        let count = self.row_count(lead);
        if count == 0 || self.stopped {
            return None;
        }
        let at = self
            .highlight
            .as_deref()
            .and_then(|path| self.position(lead, path));
        let last = count - 1;
        let next = match (at, by.signum()) {
            (None, -1) => last,
            (None, _) => 0,
            (Some(at), -1) => at.saturating_sub(by.unsigned_abs() as usize),
            (Some(at), _) => (at + by.unsigned_abs() as usize).min(last),
        };
        self.highlight = self.path_at(lead, next);
        self.highlight.as_deref()
    }

    /// Highlights the row whose path is `path`, as a press on it does
    /// before it opens it.
    pub fn highlight_row(&mut self, path: &str) {
        self.seeking = None;
        self.typed = None;
        self.highlight = Some(path.to_owned());
    }

    /// Takes the typed `text` at `now` toward the name being typed, and
    /// highlights the first row whose name starts with it. A name no row
    /// read so far matches waits for the folder's later pages. Returns
    /// whether the highlight moved.
    pub fn typed(&mut self, lead: Option<&Row>, text: &str, now: Instant) -> bool {
        let text = text.to_lowercase();
        if self.stopped || (text.trim().is_empty() && self.typed.is_none()) {
            return false;
        }
        let prefix = match self.typed.take() {
            Some((prefix, at)) if now.saturating_duration_since(at) < TYPE_PAUSE => prefix + &text,
            _ => text,
        };
        self.typed = Some((prefix.clone(), now));
        let found = self
            .find_name(lead, &prefix)
            .and_then(|index| self.path_at(lead, index));
        match found {
            Some(path) => {
                self.seeking = None;
                let moved = self.highlight.as_deref() != Some(path.as_str());
                self.highlight = Some(path);
                moved
            }
            None => {
                let more = matches!(
                    &self.view,
                    View::Folder(Open {
                        reading: Reading::First | Reading::More,
                        ..
                    })
                );
                self.seeking = more.then_some(prefix);
                false
            }
        }
    }

    /// The read on its way, by its number, for a test that answers it late.
    #[cfg(any(test, feature = "test-support"))]
    pub fn asked_request(&self) -> Option<u64> {
        self.asked.as_ref().map(|asked| asked.request)
    }

    /// Whether a read is on its way.
    pub fn read_on_its_way(&self) -> bool {
        self.asked.is_some()
    }

    /// Drops the read on its way, whose answer can't land while another
    /// dialog covers the browser, and leaves the same read due again: the
    /// first page, or the open folder's page with the same cursor. What
    /// was read, the highlight and a typed name waiting for later pages
    /// stay. The read goes again with a new number once the browser is
    /// shown, so the dropped read's answer, coming late, lands nowhere.
    /// Returns whether a read was dropped.
    pub fn retire_read(&mut self) -> bool {
        if self.asked.take().is_none() {
            return false;
        }
        if let View::Places(load @ Load::Reading) = &mut self.view {
            *load = Load::Due;
        }
        true
    }

    /// Stops the browser for good, keeping what it shows in sight: the
    /// read on its way is dropped, the highlight and a typed name go, a
    /// press drawn before counts no more, and it reads and moves no more.
    pub fn freeze(&mut self) {
        self.visit += 1;
        self.asked = None;
        self.highlight = None;
        self.typed = None;
        self.seeking = None;
        self.stopped = true;
    }

    /// Stops the browser for good and clears everything it showed: the
    /// folder, its crumbs and rows, the highlight and a typed name.
    pub fn clear(&mut self) {
        self.show(View::Places(Load::Due));
        self.stopped = true;
    }
}

impl Listed {
    /// Adds a page's subfolders, leaving out any already listed, keeps its
    /// cursor, and says how far the reading has got: complete after the
    /// last page, even one that adds nothing; reading on after a page that
    /// listed a folder not read before; stopped after a page that promises
    /// more but listed none, since reading on could go on for ever without
    /// showing a folder.
    fn take(&mut self, folders: Vec<Folder>, cursor: Option<String>) -> Reading {
        let before = self.folders.len();
        for folder in folders {
            if !self.index.contains_key(&folder.path) {
                self.index.insert(folder.path.clone(), self.folders.len());
                self.folders.push(folder);
            }
        }
        let added = self.folders.len() > before;
        if let Some(cursor) = &cursor {
            self.cursors.push(cursor.clone());
        }
        let more = cursor.is_some();
        self.cursor = cursor;
        match (more, added) {
            (false, _) => Reading::Complete,
            (true, true) => Reading::More,
            (true, false) => Reading::Failed(Failure::Unreadable),
        }
    }
}

/// Whether `name` starts with the typed `prefix`, already in lower case,
/// ignoring case, without copying the name.
fn starts_with(name: &str, prefix: &str) -> bool {
    let mut name = name.chars().flat_map(char::to_lowercase);
    prefix.chars().all(|wanted| name.next() == Some(wanted))
}

#[cfg(test)]
mod tests;
