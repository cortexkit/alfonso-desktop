//! Presentation order on Chats. Import setup still uses the destination
//! groups, not this list of the folders the chats came from.

use std::collections::BTreeSet;

use super::{Group, GroupKey, Picks, Place, key, title_line};
use crate::panes::import049::found::{OPENCODE1, off};
use crate::panes::import049::memories::Tick;
use crate::panes::import049::places::Stands;
use crate::panes::import049::{count, folder_name, harness_words};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Section {
    Ready,
    Missing,
    Drive,
}

pub const SECTIONS: [Section; 3] = [Section::Ready, Section::Missing, Section::Drive];
pub const FIND: &str = "Find them in another folder…";
pub const CLEAR: &str = "Clear the choice";
pub const WHERE: &str = "Choose where their chats go. What you leave open doesn’t come along.";
pub const CONNECT: &str = "Connect the drive and scan again, or choose where their chats go.";
pub const NO_MATCH: &str = "None of the open folders matched.";
pub const CANT_READ: &str = "This folder couldn’t be read. No choices changed.";

impl Section {
    pub fn of(group: &Group) -> Self {
        match group.going.as_ref().map(|going| going.stands) {
            Some(Stands::Gone | Stands::Unknown) => Self::Missing,
            Some(Stands::Unplugged) => Self::Drive,
            _ => Self::Ready,
        }
    }

    pub fn title(self, n: usize) -> String {
        let folders = count(n, "folder", "folders");
        match (self, n) {
            (Self::Ready, _) => String::new(),
            (Self::Missing, 1) => format!("{folders} isn’t there any more"),
            (Self::Missing, _) => format!("{folders} aren’t there any more"),
            (Self::Drive, _) => format!("{folders} on a drive that isn’t connected"),
        }
    }
}

/// A choice can change which chats can be picked but never their positions.
pub fn groups<'a, 'b>(folders: &'a [Group<'b>]) -> Vec<&'a Group<'b>> {
    let mut groups: Vec<_> = folders.iter().collect();
    groups.sort_by(|a, b| {
        let newest = |group: &Group| group.chats.first().map(|chat| chat.updated_ms);
        Section::of(a)
            .cmp(&Section::of(b))
            .then_with(|| newest(b).cmp(&newest(a)))
            .then_with(|| a.folder.cmp(&b.folder))
            .then_with(|| a.key.cmp(&b.key))
    });
    groups
}

pub fn order(folders: &[Group], expanded: &BTreeSet<GroupKey>) -> Vec<Place> {
    let groups = groups(folders);
    let mut order = Vec::new();
    for section in SECTIONS {
        let mut in_section = groups
            .iter()
            .filter(|group| Section::of(group) == section)
            .peekable();
        if section != Section::Ready && in_section.peek().is_some() {
            order.push(Place::Section(section));
        }
        for group in in_section {
            if group.going.is_some() {
                order.push(Place::Goes(group.key.clone()));
            }
            if section == Section::Ready && group.memories.is_some() {
                order.push(Place::Memories(group.key.clone()));
            }
            if section == Section::Ready || (group.chats.len() > 1 && expanded.contains(&group.key))
            {
                order.extend(group.chats.iter().map(|chat| Place::Chat(key(chat))));
            }
        }
    }
    order
}

pub fn folder_parts(folder: &str) -> (String, &str) {
    let whole = folder.trim_end_matches(['/', '\\']);
    let name = folder_name(folder);
    let parent = whole.rsplit_once(['/', '\\']).map_or("", |(parent, _)| {
        if parent.is_empty() {
            &whole[..1]
        } else {
            parent
        }
    });
    (name, parent)
}

pub fn multiple_programs(folders: &[Group]) -> bool {
    let mut names = folders.iter().flat_map(|group| &group.chats).map(|chat| {
        if chat.from_opencode1() {
            OPENCODE1.into()
        } else {
            harness_words(&chat.harness)
        }
    });
    names
        .next()
        .is_some_and(|first| names.any(|name| name != first))
}

pub fn contents(group: &Group) -> String {
    match group.chats.as_slice() {
        [] => "Memories only".into(),
        [chat] => title_line(&chat.title),
        chats => count(chats.len(), "chat", "chats"),
    }
}

/// Whether any, all, or none of the selectable contents are picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Unavailable,
    None,
    Some,
    All,
}

pub fn pick(group: &Group, picks: &Picks) -> Pick {
    if group
        .going
        .as_ref()
        .is_none_or(|going| going.into.is_none())
    {
        return Pick::Unavailable;
    }
    let can = group
        .chats
        .iter()
        .filter(|chat| off(chat).is_none())
        .count();
    let picked = group.picked(picks).len();
    match (can, picked, group.tick(picks)) {
        (0, _, Some(Tick::On)) => Pick::All,
        (0, _, Some(Tick::Off)) => Pick::None,
        (0, _, _) => Pick::Unavailable,
        (_, 0, _) => Pick::None,
        (can, picked, _) if can == picked => Pick::All,
        _ => Pick::Some,
    }
}

pub fn toggle(group: &Group, picks: &mut Picks) -> bool {
    let pick = pick(group, picks);
    if pick == Pick::Unavailable {
        return false;
    }
    if group.chats.iter().all(|chat| off(chat).is_some()) {
        return picks.toggle_memories(group);
    }
    for chat in group.chats.iter().filter(|chat| off(chat).is_none()) {
        if pick == Pick::All {
            picks.picked.remove(&key(chat));
        } else {
            picks.picked.insert(key(chat));
        }
    }
    true
}
