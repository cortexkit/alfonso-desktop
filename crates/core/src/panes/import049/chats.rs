//! The sheet's second page: the chats to bring, grouped by the project their
//! folder belongs to, or by folder where it belongs to none yet. A chat that
//! can't come is greyed with its reason; one already imported names its
//! Alfonso; a Pi chat that may be a subagent is marked and starts unpicked.
//! A project's memories and notes have a row over its chats ([`super::memories`]).

use std::collections::{BTreeMap, BTreeSet};

use crate::clock::Zone;
use crate::wire::mc_import::{Chat, Scan, Subagent};

use super::found::{ATTACHMENT_REASON, EXTERNAL_ATTACHMENT, Off, UNPROVEN, off};
use super::memories::{Memories, Tick, of_projects};
use super::places::{Going, Old, waiting_words};
use super::{
    ChatRef, Known, KnownProject, count, folder_words, harness_words, last_active, thousands,
};

pub mod page;

pub const NEXT: &str = "Set up the projects";
pub const SELECT_ALL: &str = "Select all";
pub const DESELECT_ALL: &str = "Deselect all";
pub const NONE_PICKED: &str = "No chat picked";
pub const NEW_PROJECT: &str = "New project";
pub const MAY_BE_SUBAGENT: &str = "May be a subagent";
pub const CANT_YET: &str = "Can’t import yet";
/// A chat whose title has no words, once comments and marks are taken out.
pub const UNTITLED: &str = "Untitled chat";

/// A chat's title as one line of plain words. A harness's title is often
/// the chat's first message, which can run over many lines and carry
/// Markdown marks or an HTML comment a migration left at its start; a row
/// shows one line, so line breaks become spaces and the marks go.
pub fn title_line(title: &str) -> String {
    let mut text = String::with_capacity(title.len());
    let mut rest = title;
    while let Some(start) = rest.find("<!--") {
        text.push_str(&rest[..start]);
        // An unclosed comment runs to the end of its line.
        rest = match rest[start..].find("-->") {
            Some(end) => &rest[start + end + 3..],
            None => rest[start..]
                .find('\n')
                .map_or("", |end| &rest[start + end..]),
        };
    }
    text.push_str(rest);
    let plain: String = text
        .lines()
        .map(|line| {
            line.trim_start()
                .trim_start_matches('#')
                .trim_start_matches(['-', '*', '>'])
        })
        .collect::<Vec<_>>()
        .join(" ")
        .replace("**", "")
        .replace("__", "")
        .replace('`', "");
    let words: Vec<&str> = plain.split_whitespace().collect();
    if words.is_empty() {
        UNTITLED.into()
    } else {
        words.join(" ")
    }
}

/// The chat a scan row names.
pub fn key(chat: &Chat) -> ChatRef {
    ChatRef {
        harness: chat.harness.clone(),
        session: chat.session.clone(),
    }
}

/// Which chats are picked. A chat gets its first pick the first time a
/// scan shows it: picked when it can come, unless it may be a subagent.
/// After that only the person changes it, so a second scan keeps their
/// picks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picks {
    picked: BTreeSet<ChatRef>,
    seen: BTreeSet<ChatRef>,
    /// What the person said of a project's memories and notes, by project.
    memories: BTreeMap<GroupKey, bool>,
}

impl Picks {
    /// Gives each chat this scan shows for the first time its first pick.
    /// Returns whether a pick changed.
    pub fn seed(&mut self, scan: &Scan) -> bool {
        let mut changed = false;
        for chat in &scan.chats {
            let chat_key = key(chat);
            if !self.seen.insert(chat_key.clone()) {
                continue;
            }
            if off(chat).is_none() && chat.subagent != Subagent::Maybe {
                changed |= self.picked.insert(chat_key);
            }
        }
        changed
    }

    /// Whether `scan` shows a chat these picks haven't seen, which
    /// [`Self::seed`] would give its first pick.
    pub fn unseen(&self, scan: &Scan) -> bool {
        scan.chats
            .iter()
            .any(|chat| !self.seen.contains(&key(chat)))
    }

    /// Picks or unpicks `chat`, when it can come.
    pub fn toggle(&mut self, chat: &ChatRef, scan: &Scan) -> bool {
        let can = scan
            .chats
            .iter()
            .any(|one| key(one) == *chat && off(one).is_none());
        if !can {
            return false;
        }
        if !self.picked.remove(chat) {
            self.picked.insert(chat.clone());
        }
        true
    }

    pub(super) fn unpick(&mut self, chat: &ChatRef) {
        self.picked.remove(chat);
    }

    pub(super) fn leave_memories(&mut self, project: &GroupKey) {
        self.memories.insert(project.clone(), false);
    }

    /// Change all selectable chats in this scan, including those outside the
    /// viewport. A possible subagent starts unchecked but can be picked just
    /// like any other selectable row. Unavailable chats stay untouched.
    pub fn set_all(&mut self, scan: &Scan, select: bool) {
        for chat in scan.chats.iter().filter(|chat| off(chat).is_none()) {
            if select {
                self.picked.insert(key(chat));
            } else {
                self.picked.remove(&key(chat));
            }
        }
    }

    /// What the person said of the memories and notes of project `key`.
    pub(super) fn said(&self, key: &GroupKey) -> Option<bool> {
        self.memories.get(key).copied()
    }

    /// Ticks or unticks the memories and notes of `group`, unless they come
    /// with a chat of it.
    pub fn toggle_memories(&mut self, group: &Group) -> bool {
        let on = match group.tick(self) {
            Some(Tick::On) => false,
            Some(Tick::Off) => true,
            Some(Tick::WithChats | Tick::Waits) | None => return false,
        };
        self.memories.insert(group.key.clone(), on);
        true
    }

    /// Select all and Deselect all for the rows of memories and notes. Those
    /// of a project with a chat that can come are left to that chat.
    pub fn set_all_memories(&mut self, groups: &[Group], select: bool) {
        let has_row = |group: &&Group| group.memories.is_some_and(|row| !row.waits);
        for group in groups.iter().filter(has_row) {
            if !select || group.closed() {
                self.memories.insert(group.key.clone(), select);
            }
        }
    }

    /// Follows a project's row to the folder it stands under now. The person
    /// may have ticked it under another folder before Magic Context said that
    /// both folders are one project ([`Group::elsewhere`]).
    pub fn moved(&mut self, groups: &[Group]) {
        for group in groups {
            if let Some((home, _)) = &group.elsewhere
                && let Some(on) = self.memories.remove(&group.key)
            {
                *self.memories.entry(home.clone()).or_default() |= on;
            }
        }
    }

    /// Follows a folder that became project `new`.
    pub fn renamed(&mut self, old: &GroupKey, new: &GroupKey) {
        if let Some(on) = self.memories.remove(old) {
            self.memories.insert(new.clone(), on);
        }
    }

    /// Whether `chat` is picked and can come.
    pub fn picked(&self, chat: &Chat) -> bool {
        self.picked.contains(&key(chat)) && off(chat).is_none()
    }
}

/// What a group gathers: a project the registry lists, or a folder that is
/// no project yet.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GroupKey {
    Project(String),
    Folder(String),
}

/// One group of chats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group<'a> {
    pub key: GroupKey,
    /// The folder, as the person reads it.
    pub folder: String,
    /// The folder as it is, which a new project is made for.
    pub path: String,
    pub project: Option<&'a KnownProject>,
    /// Newest first.
    pub chats: Vec<&'a Chat>,
    /// Its row for the project's memories and notes, once
    /// [`offer`](super::memories::offer) gave it one.
    pub memories: Option<Memories>,
    /// The group whose row brings this one's memories, and its folder as the
    /// person reads it, where both are folders of one project.
    pub elsewhere: Option<(GroupKey, String)>,
    /// A quiet line in the place of that row, about memories that go
    /// elsewhere or can't come ([`super::places`]).
    pub note: Option<String>,
    /// The menu of a folder that can't be a project as it stands.
    pub going: Option<Going>,
    /// The folder each chat was in that comes from another one, as the person
    /// reads it.
    pub from: BTreeMap<ChatRef, String>,
    /// The old projects whose memories come into this one by their id.
    pub olds: Vec<Old>,
    /// Whether what was remembered where such chats come from stays behind.
    pub left: bool,
}

/// The group of `folder`, without a chat: its project's, by the folder of the
/// project that holds it, or the folder's own.
pub(super) fn empty_group<'a>(folder: &str, known: &'a Known) -> Group<'a> {
    let project = known.project_of(folder);
    let (key, path) = match project {
        Some(project) => (
            GroupKey::Project(project.id.clone()),
            project
                .roots
                .iter()
                .filter(|root| super::inside(folder, root))
                .max_by_key(|root| root.len())
                .cloned()
                .unwrap_or_else(|| folder.to_owned()),
        ),
        None => {
            let folder = folder.trim_end_matches(['/', '\\']).to_owned();
            (GroupKey::Folder(folder.clone()), folder)
        }
    };
    Group {
        key,
        folder: folder_words(&path, known.home.as_deref()),
        path,
        project,
        chats: Vec::new(),
        memories: None,
        elsewhere: None,
        note: None,
        going: None,
        from: BTreeMap::new(),
        olds: Vec::new(),
        left: false,
    }
}

impl Group<'_> {
    /// What the group's line says beside its folder. A project that already
    /// has a head names it here, since every chat picked in it becomes a
    /// new Alfonso reporting to that head.
    pub fn says(&self) -> String {
        match self.project {
            Some(project) => match project.head.as_deref() {
                Some(head) => format!(
                    "Project: {} \u{b7} New Fonsos report to {head}",
                    project.name
                ),
                None => already(project),
            },
            // The folder on the old chat is not necessarily the project the
            // person chose during import. Only a new import can create one.
            None if !self.chats.is_empty()
                && self
                    .chats
                    .iter()
                    .all(|chat| matches!(off(chat), Some(Off::Imported(_))))
                && self.memories.is_none() =>
            {
                "Already imported".into()
            }
            None => NEW_PROJECT.into(),
        }
    }

    /// The project's name: the registry's, or the folder's last part for
    /// one the import makes.
    pub fn name(&self) -> String {
        match self.project {
            Some(project) => project.name.clone(),
            None => super::folder_name(&self.path),
        }
    }

    /// Whether none of its chats can come.
    fn closed(&self) -> bool {
        self.chats.iter().all(|chat| off(chat).is_some())
    }

    /// Whether none could, also once the person said where they go.
    pub(super) fn nothing_to_pick(&self) -> bool {
        self.chats
            .iter()
            .all(|chat| off(chat).is_some_and(|off| !waits(&off)))
    }

    /// The group's picked chats, newest first.
    pub fn picked(&self, picks: &Picks) -> Vec<&Chat> {
        self.chats
            .iter()
            .copied()
            .filter(|chat| picks.picked(chat))
            .collect()
    }
}

/// Whether a chat only waits for the person to say where it goes.
fn waits(off: &Off) -> bool {
    matches!(off, Off::Unsupported(Some(code)) if waiting_words(code).is_some())
}

/// "Already a project: ‹name›", for a folder the registry lists.
pub fn already(project: &KnownProject) -> String {
    format!("Already a project: {}", project.name)
}

/// The scan's chats grouped: each under the project its folder belongs to,
/// else under its own folder. Groups with a chat that can be picked come
/// first, so the person doesn't scroll past projects that bring nothing;
/// within each part, the group with the most recently active chat first.
pub fn groups<'a>(scan: &'a Scan, known: &'a Known) -> Vec<Group<'a>> {
    let mut groups: Vec<Group<'a>> = Vec::new();
    for chat in &scan.chats {
        let mut new = empty_group(&chat.folder, known);
        match groups.iter_mut().find(|group| group.key == new.key) {
            Some(group) => group.chats.push(chat),
            None => {
                new.chats.push(chat);
                groups.push(new);
            }
        }
    }
    for group in &mut groups {
        group
            .chats
            .sort_by(|a, b| b.updated_ms.cmp(&a.updated_ms).then(a.title.cmp(&b.title)));
    }
    groups.sort_by(|a, b| {
        let newest = |group: &Group| group.chats.first().map_or(0, |chat| chat.updated_ms);
        // A folder that waits for the person's choice stays where it is once
        // they made it.
        a.nothing_to_pick()
            .cmp(&b.nothing_to_pick())
            .then(newest(b).cmp(&newest(a)))
            .then(a.folder.cmp(&b.folder))
    });
    groups
}

/// The groups that hold a picked chat.
pub fn picked_groups<'a>(groups: &'a [Group<'a>], picks: &Picks) -> Vec<&'a Group<'a>> {
    groups
        .iter()
        .filter(|group| !group.picked(picks).is_empty())
        .collect()
}

/// A mark beside a chat's title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark(pub String);

/// One chat's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub chat: ChatRef,
    /// Its title as one line; see [`title_line`].
    pub title: String,
    /// Its size, or why it can't come.
    pub sub: String,
    /// Why it can't come, read out with the row: the line under its title.
    pub why: Option<String>,
    pub harness: String,
    pub when: String,
    /// What Legacy Magic Context holds for it; empty for a chat that can't
    /// come.
    pub history: String,
    pub mark: Option<Mark>,
    /// Whether it can be picked.
    pub can: bool,
    pub picked: bool,
}

impl Row {
    /// A chat's size and summaries, in one quiet line beside the title.
    pub fn detail(&self) -> String {
        if self.history.is_empty() || self.history == "None" {
            self.sub.clone()
        } else {
            format!("{} · {}", self.sub, self.history)
        }
    }
}

/// What a chat that can't come shows: its mark and the line under its
/// title.
fn off_words(off: &Off, known: &Known) -> (String, String) {
    if let Off::Unsupported(Some(code)) = off
        && let Some(words) = waiting_words(code)
    {
        // Its heading says what it waits for.
        return (String::new(), words.into());
    }
    match off {
        Off::Unsupported(Some(code)) if code == UNPROVEN => (
            CANT_YET.into(),
            "Started on an OpenCode release before 2.4.".into(),
        ),
        Off::Unsupported(Some(code)) if code == EXTERNAL_ATTACHMENT => {
            (CANT_YET.into(), ATTACHMENT_REASON.into())
        }
        Off::Unsupported(_) => (CANT_YET.into(), String::new()),
        Off::Imported(agent) => match agent.as_ref().and_then(|id| known.agents.get(id)) {
            Some(name) => (
                format!("Imported \u{b7} {name}"),
                format!("Continues as {name}"),
            ),
            None => (
                "Imported".into(),
                "Imported before, as a Fonso not shown here.".into(),
            ),
        },
        Off::Retired => ("Imported before".into(), "Its Fonso was retired".into()),
    }
}

/// A chat's size, as the line under its title.
fn size(chat: &Chat) -> String {
    format!(
        "{} {}",
        thousands(chat.messages),
        if chat.messages == 1 {
            "message"
        } else {
            "messages"
        }
    )
}

/// One group's rows, newest first.
pub fn rows(group: &Group, known: &Known, picks: &Picks, now: i64, zone: Zone) -> Vec<Row> {
    group
        .chats
        .iter()
        .map(|chat| {
            let off = off(chat);
            let (mark, sub, history, why) = match &off {
                Some(off) => {
                    let (mark, sub) = off_words(off, known);
                    let mark = (!mark.is_empty()).then_some(Mark(mark));
                    let why = (!sub.is_empty()).then(|| sub.clone());
                    (mark, sub, String::new(), why)
                }
                None => (
                    (chat.subagent == Subagent::Maybe).then(|| Mark(MAY_BE_SUBAGENT.into())),
                    size(chat),
                    chat.history.as_ref().map_or_else(
                        || "None".into(),
                        |history| count(history.summaries as usize, "summary", "summaries"),
                    ),
                    None,
                ),
            };
            Row {
                chat: key(chat),
                title: title_line(&chat.title),
                sub,
                why,
                // The person knows it from there, though OpenCode 2 goes on
                // with it.
                harness: if chat.from_opencode1() {
                    super::found::OPENCODE1.into()
                } else {
                    harness_words(&chat.harness)
                },
                when: last_active(now, chat.updated_ms, zone),
                history,
                mark,
                can: off.is_none(),
                picked: picks.picked(chat),
            }
        })
        .collect()
}

/// The line over the list: how many chats are picked, in how many projects,
/// and how many more projects come with their memories and notes alone.
pub fn about(groups: &[Group], picks: &Picks) -> String {
    let chats: usize = groups.iter().map(|group| group.picked(picks).len()).sum();
    let alone = groups.iter().filter(|group| group.alone(picks)).count();
    match (chats, alone) {
        (0, 0) => return NONE_PICKED.into(),
        (0, alone) => {
            return crate::phrases::capitalized(&format!("{} picked", of_projects(alone)));
        }
        _ => {}
    }
    let projects = picked_groups(groups, picks).len();
    let mut line = format!(
        "{} picked in {}",
        count(chats, "chat", "chats"),
        count(projects, "project", "projects")
    );
    if alone > 0 {
        line.push_str(&format!(
            ", and the memories of {} more",
            thousands(alone as u64)
        ));
    }
    line
}

/// Whether anything is picked: a chat, or a project's memories and notes.
pub fn any_picked(groups: &[Group], picks: &Picks) -> bool {
    groups
        .iter()
        .any(|group| group.alone(picks) || !group.picked(picks).is_empty())
}

/// Whether Select all has anything left to pick.
pub fn any_unpicked(groups: &[Group], picks: &Picks) -> bool {
    groups.iter().any(|group| {
        (group.closed() && group.tick(picks) == Some(Tick::Off))
            || group
                .chats
                .iter()
                .any(|chat| off(chat).is_none() && !picks.picked(chat))
    })
}

/// A row the arrow keys reach.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    /// A section heading with a button of its own.
    Section(page::Section),
    /// The menu in the heading of a folder that can't stay as it is.
    Goes(GroupKey),
    /// A project's memories and notes, also while they come with its chats:
    /// a pick then never moves the rows after it.
    Memories(GroupKey),
    Chat(ChatRef),
}

/// The rows the arrow keys move through, in the order the list shows them:
/// each folder's menu, its project's memories and notes, then its chats that
/// can be picked.
pub fn order(groups: &[Group]) -> Vec<Place> {
    groups
        .iter()
        .flat_map(|group| {
            let chats = group.chats.iter().filter(|chat| off(chat).is_none());
            let row = group.memories.filter(|row| !row.waits);
            group
                .going
                .iter()
                .map(|_| Place::Goes(group.key.clone()))
                .chain(row.map(|_| Place::Memories(group.key.clone())))
                .chain(chats.map(|chat| Place::Chat(key(chat))))
        })
        .collect()
}

/// The row an arrow key moves to from `at`, `by` rows on, kept within the
/// list.
pub fn step(order: &[Place], at: Option<&Place>, by: isize) -> Option<Place> {
    let last = order.len().checked_sub(1)?;
    let next = match at.and_then(|at| order.iter().position(|one| one == at)) {
        Some(place) => place.saturating_add_signed(by).min(last),
        None if by < 0 => last,
        None => 0,
    };
    order.get(next).cloned()
}
