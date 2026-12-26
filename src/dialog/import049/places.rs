//! The folders of the chats' page that can't be projects as they stand: the
//! menu in such a folder's heading, and where its chats go on the pages after
//! it. The rules and words are `alfonso_core::panes::import049::places`'s.
//!
//! A choice writes nothing: it only changes what the next press on Import
//! sends.

use std::borrow::Cow;

use alfonso_core::panes::details_dialog::harness::Label;
use alfonso_core::panes::import049::Known;
use alfonso_core::panes::import049::chats::{self, Group, GroupKey, Place};
use alfonso_core::panes::import049::places::{self as rules, Choice, Folders, Places};
use alfonso_core::wire::mc_import::Scan;
use rune::{El, Tx, el, row};

use super::draw::{LINE, choice};
use super::{Opened, chat_key, folders as gone, known, opened, opened_mut, programs};
use crate::dialog::words;
use crate::icons;
use crate::state::{App, WindowId};
use crate::ui::scale::{S8, S12};
use crate::ui::{REGULAR, SEMIBOLD, icon};

/// How wide a folder's menu is.
const MENU_W: f32 = 220.;
/// The sizes of a heading's icon and words.
const ICON: f32 = 14.;
const WORDS: f32 = 12.;

/// The key of the heading that has the menu keyed [`chat_key`]`(at)`.
pub(super) fn heading_key(at: usize) -> String {
    format!("import049-heading-{at}")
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
    Some(chats::order(&folders(s, opened, &scan, &known).groups))
}

/// A folder's heading. `at` is the place of its menu among the rows the arrows
/// move through, when it has one, with whether that menu is open.
pub(super) fn heading(
    s: &App,
    folder: &str,
    says: &str,
    menu: Option<(&Menu, usize)>,
    on: usize,
) -> El {
    let p = &s.palette;
    let line = row()
        .w_full()
        .min_w(0.)
        .h(LINE)
        .px(S12)
        .gap(S8)
        .center_y()
        .child(icon(&icons::FOLDER, ICON, p.ink_3).a11y_hidden())
        .child(
            words(folder.to_owned(), WORDS, SEMIBOLD, p.ink)
                .nowrap()
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(
            words(says.to_owned(), WORDS, REGULAR, p.ink_3)
                .nowrap()
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    let Some((menu, at)) = menu else {
        return line;
    };
    let key = menu.key.clone();
    let shown = Label {
        name: menu.shown.clone(),
        detail: None,
    };
    let field = choice(
        s,
        chat_key(at),
        &format!("{folder}, {}", menu.before.trim_end_matches(':')),
        &shown,
        MENU_W,
        move |s, tx| open(s, &key, tx),
    );
    line.key(heading_key(at))
        .child(el().grow(1.))
        .child(
            words(menu.before, WORDS, REGULAR, p.ink_3)
                .nowrap()
                .a11y_hidden(),
        )
        .child(
            crate::menu::trigger(field, menu.open)
                .min_w(MENU_W)
                .focus_selected(at == on),
        )
}

/// What a heading's menu shows while it is closed.
#[derive(Clone)]
pub(super) struct Menu {
    key: GroupKey,
    before: &'static str,
    shown: String,
    open: bool,
}

impl Menu {
    pub(super) fn of(s: &App, which: WindowId, group: &Group, at: usize) -> Option<Self> {
        let (before, shown) = group.menu_words()?;
        let open = s
            .windows
            .get(which)
            .menu
            .as_ref()
            .is_some_and(|menu| menu.anchored_to(&chat_key(at)));
        Some(Self {
            key: group.key.clone(),
            before,
            shown,
            open,
        })
    }
}

/// Opens the menu of the folder `key`.
pub(super) fn open(s: &mut App, key: &GroupKey, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(sheet) = opened(s, which) else {
        return;
    };
    let Some(scan) = scan(s, sheet) else {
        return;
    };
    let known = known(s);
    let groups = folders(s, sheet, &scan, &known).groups;
    let Some(group) = groups.iter().find(|group| group.key == *key) else {
        return;
    };
    let order = chats::order(&groups);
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
    items.push(crate::menu::Item::action(
        rules::CHOOSE_FOLDER,
        move |s: &mut App, tx: &mut Tx| {
            let path = path.clone();
            gone::pick_folder(s, tx, rules::CHOOSE_FOLDER, move |s, which, folder, tx| {
                choose(s, which, &path, Choice::Into(folder), tx);
            });
        },
    ));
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
        && sheet.choices.insert(path.to_owned(), choice.clone()) != Some(choice)
    {
        tx.instant();
    }
}
