//! The folders of the chats' page that can't be projects as they stand: the
//! menu in such a folder's heading, and where its chats go on the pages after
//! it. The rules and words are `alfonso_core::panes::import049::places`'s.
//!
//! A choice writes nothing: it only changes what the next press on Import
//! sends.

use std::borrow::Cow;

use alfonso_core::panes::details_dialog::harness::Label;
use alfonso_core::panes::import049::chats::{self, Group, GroupKey, Place, page};
use alfonso_core::panes::import049::places::{self as rules, Choice, Folders, Places, Stands};
use alfonso_core::panes::import049::{Known, Stage};
use alfonso_core::wire::mc_import::Scan;
use rune::{El, Tx};

use super::draw::choice;
use super::{Opened, chat_key, folders as gone, known, opened, opened_mut, programs};
use crate::state::{App, WindowId};
use crate::ui::scale::{CONTROL_REGULAR, FOOT_ACTION_MAX};

/// The key of the heading that has the menu keyed [`chat_key`]`(at)`.
pub(super) fn heading_key(at: usize) -> String {
    format!("import049-heading-{at}")
}

/// A project heading can be virtualized even though its tick is a child.
pub(super) fn project_key(at: usize) -> String {
    format!("import049-project-{at}")
}

pub(super) fn section_key(section: page::Section) -> &'static str {
    match section {
        page::Section::Ready => "import049-ready",
        page::Section::Missing => "import049-find-folders",
        page::Section::Drive => "import049-scan-drive",
    }
}

pub(super) fn focus_key(order: &[Place], at: usize) -> String {
    match order.get(at) {
        Some(Place::Section(section)) => section_key(*section).to_owned(),
        _ => chat_key(at),
    }
}

pub(super) fn focused_at(order: &[Place], focused: &str) -> Option<usize> {
    focused.strip_prefix("import049-chat-").and_then(|at| at.parse().ok()).or_else(|| {
        order.iter().position(|place| matches!(place, Place::Section(section) if section_key(*section) == focused))
    })
}

pub(super) fn scroll_key(order: &[Place], at: usize) -> String {
    match &order[at] {
        Place::Goes(_) => heading_key(at),
        Place::Memories(project) => match at.checked_sub(1).and_then(|before| order.get(before)) {
            Some(Place::Goes(other)) if project == other => heading_key(at - 1),
            _ => project_key(at),
        },
        _ => focus_key(order, at),
    }
}

/// Where the old folders' chats go: as the chats' page says now, or as it said
/// when the person left it.
pub(super) fn of<'a>(s: &App, opened: &'a Opened) -> Cow<'a, Places> {
    match &opened.places {
        Some(places) => Cow::Borrowed(places),
        None => Cow::Owned(now(s, opened)),
    }
}

/// The same, as the page says now.
pub(super) fn now(s: &App, opened: &Opened) -> Places {
    let held = &s.data.import049;
    let Some(Ok(scan)) = &held.scan else {
        return Places::default();
    };
    Places::read(scan, held.projects.as_ref(), &known(s), &opened.choices)
}

/// The scan with each chat in its old folder. One whose folder waits for a
/// choice can't come yet.
pub(super) fn scan<'a>(s: &'a App, opened: &Opened) -> Option<Cow<'a, Scan>> {
    Some(of(s, opened).marked(programs::left(s, opened)?))
}

/// The folders of `scan`, which is the one [`scan`] gives, as the chats' page
/// lists them.
pub(super) fn folders<'a>(
    s: &App,
    opened: &Opened,
    scan: &'a Scan,
    known: &'a Known,
) -> Folders<'a> {
    let held = &s.data.import049;
    rules::folders(
        super::with_memories(s, opened, scan, known),
        &of(s, opened),
        held.projects.as_ref().filter(|_| held.memories_alone),
        known,
        &opened.choices,
        &opened.picks,
        (held.old_projects, held.memories_alone),
    )
}

/// Tells the projects `groups` what comes into them from the old folders.
pub(super) fn bring<'a>(s: &App, opened: &Opened, groups: &mut Vec<Group<'a>>, known: &'a Known) {
    if let Some(scan) = scan(s, opened) {
        let folders = folders(s, opened, &scan, known);
        rules::bring(groups, &folders, &of(s, opened), &scan, known);
    }
}

/// The rows of the chats' page that the arrows move through.
pub(super) fn order(s: &App, opened: &Opened) -> Option<Vec<Place>> {
    let scan = scan(s, opened)?;
    let known = known(s);
    Some(page::order(
        &folders(s, opened, &scan, &known).groups,
        &opened.expanded,
    ))
}

/// Whether the chats' page has anything the person can still decide: a chat or
/// a project's memories to pick, or a folder to choose. [`order`] also holds the
/// chats that can't come.
pub(super) fn any_to_pick(s: &App, opened: &Opened) -> bool {
    scan(s, opened).is_some_and(|scan| {
        let known = known(s);
        !chats::order(&folders(s, opened, &scan, &known).groups).is_empty()
    })
}

/// Include already chosen folders when checking for ambiguous names, but
/// never replace a destination the person has chosen.
fn missing(s: &App, sheet: &Opened) -> Option<Vec<(String, bool)>> {
    let scan = scan(s, sheet)?;
    let known = known(s);
    Some(
        folders(s, sheet, &scan, &known)
            .groups
            .into_iter()
            .filter_map(|group| {
                let going = group.going?;
                (going.stands == Stands::Gone).then_some((group.path, going.into.is_none()))
            })
            .collect(),
    )
}

pub(super) fn find(s: &mut App, tx: &mut Tx) {
    gone::pick_folder(s, tx, page::FIND, |s, which, folder, tx| {
        let Some(sheet) =
            opened(s, which).filter(|sheet| sheet.stage == Stage::Chats && sheet.finding.is_none())
        else {
            return;
        };
        if s.data.import049.scanning || s.live.is_none() {
            return;
        }
        let Some(old) = missing(s, sheet).filter(|old| old.iter().any(|(_, open)| *open)) else {
            return;
        };
        let ticket = alfonso_core::wire::outbox::new_id();
        let sheet = opened_mut(s, which).expect("the sheet that picked the folder");
        sheet.finding = Some(ticket.clone());
        sheet.find_notice = None;
        crate::source::import049::find_folders(
            s,
            which,
            ticket,
            folder,
            old.into_iter().map(|(path, _)| path).collect(),
        );
        tx.instant();
    });
}

pub(crate) fn take_find(
    s: &mut App,
    which: WindowId,
    ticket: &str,
    matches: std::io::Result<Vec<(String, String)>>,
) -> bool {
    if !s.windows.has(which) {
        return false;
    }
    let Some(sheet) = opened(s, which)
        .filter(|sheet| sheet.stage == Stage::Chats && sheet.finding.as_deref() == Some(ticket))
    else {
        return false;
    };
    let open = missing(s, sheet).unwrap_or_default();
    let sheet = opened_mut(s, which).expect("the sheet that looked for folders");
    sheet.finding = None;
    sheet.find_notice = match matches {
        Ok(matches) => {
            let mut changed = false;
            for (old, into) in matches {
                if old != into && open.iter().any(|(path, open)| *open && *path == old) {
                    sheet.choices.insert(old, Choice::Into(into));
                    changed = true;
                }
            }
            (!changed).then_some(page::NO_MATCH)
        }
        Err(_) => Some(page::CANT_READ),
    };
    true
}

/// A choice in a collapsed row changes the same individual picks as its open rows.
pub(super) fn toggle_folder(s: &mut App, key: &GroupKey, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(sheet) = opened(s, which) else {
        return;
    };
    let Some(scan) = scan(s, sheet).map(Cow::into_owned) else {
        return;
    };
    let known = known(s);
    let groups = folders(s, sheet, &scan, &known).groups;
    let Some(group) = groups
        .iter()
        .find(|group| &group.key == key && page::Section::of(group) != page::Section::Ready)
    else {
        return;
    };
    if let Some(sheet) = opened_mut(s, which)
        && page::toggle(group, &mut sheet.picks)
    {
        tx.instant();
    }
}

pub(super) fn expand(s: &mut App, key: &GroupKey, to: Option<bool>, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let Some(sheet) = opened(s, which) else {
        return false;
    };
    let Some(scan) = scan(s, sheet) else {
        return false;
    };
    let known = known(s);
    let groups = folders(s, sheet, &scan, &known).groups;
    if !groups.iter().any(|group| {
        &group.key == key
            && group.chats.len() > 1
            && page::Section::of(group) != page::Section::Ready
    }) {
        return false;
    }
    let order = page::order(&groups, &sheet.expanded);
    let Some(at) = order
        .iter()
        .position(|place| matches!(place, Place::Goes(one) if one == key))
    else {
        return false;
    };
    let sheet = opened_mut(s, which).expect("the sheet with the folder");
    let expand = to.unwrap_or_else(|| !sheet.expanded.contains(key));
    if if expand {
        sheet.expanded.insert(key.clone())
    } else {
        sheet.expanded.remove(key)
    } {
        crate::ui::focus_when_shown(tx, chat_key(at));
        tx.instant();
    }
    true
}

/// What a heading's menu shows while it is closed.
#[derive(Clone)]
pub(super) struct Menu {
    key: GroupKey,
    shown: String,
    open: bool,
    into: bool,
}

impl Menu {
    pub(super) fn of(s: &App, which: WindowId, group: &Group, at: usize) -> Option<Self> {
        let (_, shown) = group.menu_words()?;
        let open = s
            .windows
            .get(which)
            .menu
            .as_ref()
            .is_some_and(|menu| menu.anchored_to(&chat_key(at)));
        Some(Self {
            key: group.key.clone(),
            shown,
            open,
            into: group
                .going
                .as_ref()
                .is_some_and(|going| going.into.is_some()),
        })
    }

    pub(super) fn key(&self) -> &GroupKey {
        &self.key
    }

    pub(super) fn destination(&self) -> bool {
        self.into
    }

    pub(super) fn trigger(&self, s: &App, label: &str, at: usize, on: usize) -> El {
        let key = self.key.clone();
        let shown = Label {
            name: self.shown.clone(),
            detail: None,
        };
        let label = if self.into {
            format!("{label}, goes into")
        } else {
            label.to_owned()
        };
        let field = choice(
            s,
            chat_key(at),
            &label,
            &shown,
            FOOT_ACTION_MAX,
            move |s, tx| open(s, &key, tx),
        )
        .min_h(CONTROL_REGULAR)
        .h(CONTROL_REGULAR)
        .shrink_by(0.);
        crate::menu::trigger(field, self.open)
            .shrink_by(0.)
            .focus_selected(at == on)
    }
}

/// Opens the menu of the folder `key`.
pub(super) fn open(s: &mut App, key: &GroupKey, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(sheet) = opened(s, which) else {
        return;
    };
    if sheet.stage != Stage::Chats || s.data.import049.scanning {
        return;
    }
    let Some(scan) = scan(s, sheet) else {
        return;
    };
    let known = known(s);
    let groups = folders(s, sheet, &scan, &known).groups;
    let Some(group) = groups.iter().find(|group| group.key == *key) else {
        return;
    };
    let order = page::order(&groups, &sheet.expanded);
    let Some(at) = order
        .iter()
        .position(|one| *one == Place::Goes(key.clone()))
    else {
        return;
    };
    let before = group
        .menu_words()
        .map_or(rules::CHATS_GO, |(before, _)| before);
    let entries = rules::menu(group, &known);
    let path = group.path.clone();
    let checked = entries.iter().position(|entry| entry.on);
    let descriptions = entries
        .iter()
        .enumerate()
        .filter_map(|(row, entry)| Some((row, entry.under.clone()?)))
        .collect();
    let mut items: Vec<crate::menu::Item> = entries
        .into_iter()
        .map(|entry| {
            let path = path.clone();
            crate::menu::Item::action(entry.name, move |s: &mut App, tx: &mut Tx| {
                choose(s, which, &path, entry.choice, tx);
            })
        })
        .collect();
    let folder_at = items.len();
    let browse_path = path.clone();
    items.push(crate::menu::Item::action(
        rules::CHOOSE_FOLDER,
        move |s: &mut App, tx: &mut Tx| {
            let path = browse_path.clone();
            gone::pick_folder(s, tx, rules::CHOOSE_FOLDER, move |s, which, folder, tx| {
                choose(s, which, &path, Choice::Into(folder), tx);
            });
        },
    ));
    if sheet.choices.contains_key(&path) && page::Section::of(group) != page::Section::Ready {
        items.push(crate::menu::Item::action(
            page::CLEAR,
            move |s: &mut App, tx: &mut Tx| {
                if let Some(sheet) = opened_mut(s, which)
                    && sheet.choices.remove(&path).is_some()
                {
                    tx.instant();
                }
            },
        ));
    }
    let separators = if folder_at > 0 {
        vec![folder_at]
    } else {
        Vec::new()
    };
    crate::menu::Opened::new(chat_key(at), before.trim_end_matches(':'), items)
        .checked(checked)
        .highlight_checked()
        .separators(separators)
        .descriptions(descriptions)
        .show(s, tx);
}

/// Takes the person's choice for the old folder `path`.
pub(super) fn choose(s: &mut App, which: WindowId, path: &str, choice: Choice, tx: &mut Tx) {
    // The old folder itself, picked from the system's dialog, changes nothing.
    if matches!(&choice, Choice::Into(folder) if folder == path) {
        return;
    }
    if let Some(sheet) = opened_mut(s, which)
        && sheet.stage == Stage::Chats
        && sheet.choices.insert(path.to_owned(), choice.clone()) != Some(choice)
    {
        sheet.find_notice = None;
        tx.instant();
    }
}
