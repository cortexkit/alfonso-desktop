//! The Chats step lists the original folders; choosing a destination never
//! moves a row into that destination's group on this page.

use std::borrow::Cow;
use std::rc::Rc;

use alfonso_core::panes::import049::chats::{self, Group, Place, page};
use alfonso_core::panes::import049::{self as rules, Known, Stage, found, memories};
use page::{Pick, Section};
use rune::{Cursor, El, GrowthSpec, Tx, col, el, row, text};

use super::draw::{button, card, check, chip, foot};
use super::{BACK, NEXT, Opened, back, chat_key, places, set_up, toggle};
use crate::dialog::{BODY_TAB, Foot, Weight};
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::icon;
use crate::ui::scale::{
    BODY, BORDER_LINE, CONTROL_FILTER, CONTROL_LARGE, META, RADIUS_CARD, S2, S4, S6, S8, S10, S12,
    S16, S24, TITLE,
};

const VIRTUAL_AT: usize = 60;
const CHAT_HEIGHT: f32 = CONTROL_FILTER;
const FOLDER_HEIGHT: f32 = CONTROL_LARGE + S8;

enum Line {
    Project {
        /// Not the first one, so it stands a little apart from the chats above.
        apart: bool,
        folder: String,
        status: String,
        memories: Option<(memories::Row, usize)>,
        menu: Option<(places::Menu, usize)>,
    },
    Folder {
        folder: String,
        project: String,
        contents: String,
        note: Option<String>,
        menu: places::Menu,
        at: usize,
        pick: Pick,
        expanded: Option<bool>,
        divider: bool,
    },
    Chat {
        row: chats::Row,
        project: String,
        at: usize,
        program: bool,
        nested: bool,
    },
}

impl Line {
    fn virtual_key(&self, section: Section, index: usize) -> String {
        match self {
            Self::Project {
                menu: Some((_, at)),
                ..
            }
            | Self::Folder { at, .. } => places::heading_key(*at),
            Self::Project {
                memories: Some((_, at)),
                ..
            } => places::project_key(*at),
            Self::Chat { at, .. } => chat_key(*at),
            _ => format!("import049-{section:?}-line-{index}"),
        }
    }
}

pub(super) fn draw(
    s: &InWindow,
    opened: &Opened,
    destinations: &[Group],
    folders: &[Group],
    known: &Known,
) -> (El, Foot) {
    let order = page::order(folders, &opened.expanded);
    let indices: std::collections::BTreeMap<_, _> = order
        .iter()
        .enumerate()
        .map(|(i, place)| (place, i))
        .collect();
    let at = |place: &Place| indices[place];
    let ordered = page::groups(folders);
    let program = page::multiple_programs(folders);
    let picks = &opened.picks;
    let any = chats::any_picked(destinations, picks);
    let scanning = s.data.import049.scanning;
    let mut list = col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .key("import049-chats")
        .role("list")
        .label("Chats")
        .focus_group();
    for section in page::SECTIONS {
        let groups: Vec<_> = ordered
            .iter()
            .copied()
            .filter(|group| Section::of(group) == section)
            .collect();
        if groups.is_empty() {
            continue;
        }
        if section != Section::Ready {
            let position = at(&Place::Section(section));
            let can_find = groups.iter().any(|group| {
                group.going.as_ref().is_some_and(|going| {
                    going.stands == rules::places::Stands::Gone && going.into.is_none()
                })
            });
            list = list.child(section_heading(
                s,
                opened,
                section,
                groups.len(),
                position,
                can_find,
            ));
        }
        let mut lines = Vec::new();
        for (index, group) in groups.into_iter().enumerate() {
            let menu = group.going.as_ref().and_then(|_| {
                let at = at(&Place::Goes(group.key.clone()));
                Some((places::Menu::of(s, s.id(), group, at)?, at))
            });
            let nested = section != Section::Ready;
            let project = if nested {
                page::folder_parts(&group.folder).0
            } else {
                group.name()
            };
            let is_open = opened.expanded.contains(&group.key);
            if nested {
                let Some((menu, at)) = menu else { continue };
                lines.push(Line::Folder {
                    folder: group.folder.clone(),
                    project: project.clone(),
                    contents: page::contents(group),
                    note: group.note.clone(),
                    menu,
                    at,
                    pick: page::pick(group, picks),
                    expanded: (group.chats.len() > 1).then_some(is_open),
                    divider: index > 0,
                });
            } else {
                // A chat picked under another folder counts for this project's tick, too.
                let whole = destinations
                    .iter()
                    .find(|one| group.going.is_none() && one.key == group.key);
                let memories = group
                    .memories
                    .and_then(|_| memories::row(whole.unwrap_or(group), picks))
                    .map(|row| {
                        let at = at(&Place::Memories(row.key.clone()));
                        (row, at)
                    });
                let status = group
                    .note
                    .clone()
                    .or_else(|| {
                        group
                            .elsewhere
                            .as_ref()
                            .map(|(_, folder)| rules::counts::elsewhere_words(folder))
                    })
                    .unwrap_or_else(|| match group.project {
                        Some(project) if project.head.is_none() => "Already a project".into(),
                        _ => group.says(),
                    });
                lines.push(Line::Project {
                    apart: index > 0,
                    folder: group.folder.clone(),
                    status,
                    memories,
                    menu,
                });
            }
            if !nested || (is_open && group.chats.len() > 1) {
                lines.extend(
                    chats::rows(group, known, picks, s.fleet_model().now, s.zone())
                        .into_iter()
                        .map(|row| {
                            let at = at(&Place::Chat(row.chat.clone()));
                            Line::Chat {
                                row,
                                project: project.clone(),
                                at,
                                program,
                                nested,
                            }
                        }),
                );
            }
        }
        list = list.child(section_card(s, section, lines, opened.chat_at));
    }
    let mut feet = rules::hints(Stage::Chats, false, None);
    if folders
        .iter()
        .any(|group| Section::of(group) != Section::Ready && group.chats.len() > 1)
    {
        feet.insert(2, (&["←", "→"], "Fold / open"));
    }
    let mut foot = foot(feet, false, None, s);
    foot.actions = vec![
        button(s, BACK, rules::BACK, Weight::Plain, true, back),
        button(
            s,
            NEXT,
            chats::NEXT,
            Weight::Primary,
            any && !scanning,
            set_up,
        ),
    ];
    (
        col()
            .w_full()
            .min_w(0.)
            .px(S16 + S4)
            .py(S16)
            .gap(S8)
            .children(super::programs::over_chats(s, opened))
            .child(toolbar(s, destinations, opened, scanning))
            .child(list.opacity(if scanning { 0.55 } else { 1. }))
            .children(super::memories_row::notes(s)),
        foot,
    )
}

fn toolbar(s: &App, groups: &[Group], opened: &Opened, scanning: bool) -> El {
    let all = |key: &'static str, label, enabled, select| {
        crate::ui::action::compact(s, label, None, enabled && !scanning, move |s, tx| {
            super::set_all(s, select, tx)
        })
        .key(key)
        .tab_index(BODY_TAB)
        .press_on_return()
    };
    let picks = &opened.picks;
    row()
        .w_full()
        .min_w(0.)
        .px(S16)
        .gap(S6)
        .center_y()
        .child(
            text(chats::about(groups, picks))
                .font(BODY)
                .color(s.palette.ink_2)
                .key("import049-about")
                .grow(1.)
                .w(0.)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(all(
            super::SELECT_ALL,
            chats::SELECT_ALL,
            chats::any_unpicked(groups, picks),
            true,
        ))
        .child(all(
            super::DESELECT_ALL,
            chats::DESELECT_ALL,
            chats::any_picked(groups, picks),
            false,
        ))
}

fn section_heading(
    s: &App,
    opened: &Opened,
    section: Section,
    n: usize,
    at: usize,
    can_find: bool,
) -> El {
    let (label, sentence, press) = match section {
        Section::Missing => (
            page::FIND,
            opened.find_notice.unwrap_or(page::WHERE),
            places::find as fn(&mut App, &mut Tx),
        ),
        Section::Drive => (
            found::SCAN_AGAIN,
            page::CONNECT,
            super::scan_again as fn(&mut App, &mut Tx),
        ),
        Section::Ready => return el(),
    };
    let enabled = section == Section::Drive
        || (can_find && opened.finding.is_none() && !s.data.import049.scanning);
    row()
        .w_full()
        .min_w(0.)
        .px(S16)
        .gap(S10)
        .center_y()
        .child(
            col()
                .grow(1.)
                .w(0.)
                .min_w(0.)
                .shrink()
                .child(
                    text(section.title(n))
                        .font(TITLE)
                        .color(s.palette.ink)
                        .wrap(),
                )
                .child(
                    text(sentence)
                        .font(META)
                        .color(s.palette.ink_3)
                        .wrap()
                        .role("status"),
                ),
        )
        .child(
            crate::ui::action::compact(s, label, None, true, move |s, tx| {
                if enabled {
                    press(s, tx);
                }
            })
            .key(places::section_key(section))
            .tab_index(BODY_TAB)
            .focus_selected(at == opened.chat_at)
            .aria_disabled(!enabled)
            .cursor(crate::ui::hand_if(enabled))
            .press_on_return(),
        )
}

fn section_card(s: &App, section: Section, lines: Vec<Line>, on: usize) -> El {
    let height = if section == Section::Ready {
        CHAT_HEIGHT
    } else {
        FOLDER_HEIGHT
    };
    let list = card(s)
        .px(S8)
        .py(if section == Section::Ready { S6 } else { S2 });
    if lines.len() < VIRTUAL_AT {
        return list.children(lines.iter().map(|one| line(s, one, on, height)));
    }
    let lines = Rc::new(lines);
    let keys = lines.clone();
    list.growth(GrowthSpec::default()).virtual_rows(
        lines.len(),
        height,
        move |_: &App, i| Cow::Owned(keys[i].virtual_key(section, i)),
        move |s: &App, i| lines.get(i).map_or_else(el, |one| line(s, one, on, height)),
    )
}

fn quiet(s: &App, words: impl Into<String>) -> El {
    text(words.into())
        .font(META)
        .color(s.palette.ink_3)
        .nowrap()
        .min_w(0.)
        .shrink()
        .truncate()
}

fn folder_words(s: &App, folder: &str) -> El {
    let (name, parent) = page::folder_parts(folder);
    row()
        .min_w(0.)
        .shrink()
        .center_y()
        .gap(S8)
        .child(icon(&icons::FOLDER, S16, s.palette.ink_3).a11y_hidden())
        .child(
            text(name)
                .font(TITLE)
                .color(s.palette.ink)
                .nowrap()
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children((!parent.is_empty()).then(|| quiet(s, parent)))
        .help(folder.to_owned())
}

fn line(s: &App, line: &Line, on: usize, height: f32) -> El {
    let p = &s.palette;
    let base = row()
        .w_full()
        .min_w(0.)
        .h(height)
        .px(S12)
        .gap(S8)
        .center_y()
        .radius(RADIUS_CARD);
    match line {
        Line::Project {
            apart,
            folder,
            status,
            memories,
            menu,
        } => {
            let key = if let Some((_, at)) = menu {
                Some(places::heading_key(*at))
            } else {
                memories.as_ref().map(|(_, at)| places::project_key(*at))
            };
            let line = base
                .child(folder_words(s, folder))
                .child(quiet(s, status).help(status.clone()))
                .child(el().grow(1.));
            let line = if let Some(key) = key {
                line.key(key)
            } else {
                line
            };
            let line = line
                .children(
                    memories
                        .as_ref()
                        .map(|(row, at)| super::memories_row::draw(s, row, *at, *at == on)),
                )
                .children(
                    menu.as_ref()
                        .map(|(menu, at)| menu.trigger(s, folder, *at, on)),
                );
            if *apart {
                col().w_full().min_w(0.).pt(S8).child(line)
            } else {
                line
            }
        }
        Line::Folder {
            folder,
            project,
            contents,
            note,
            menu,
            at,
            pick,
            expanded,
            divider,
        } => {
            let key = menu.key().clone();
            let words = match pick {
                Pick::Unavailable => "not available to pick",
                Pick::None => "not picked",
                Pick::Some => "some chats picked",
                Pick::All => "picked",
            };
            let picked = *pick != Pick::Unavailable;
            let tick = row()
                .h(CONTROL_LARGE)
                .center_y()
                .role("checkbox")
                .label(format!("{project}, {contents}, {words}"))
                .aria_disabled(!picked)
                .child(
                    crate::ui::tick::tick_box(
                        p,
                        match pick {
                            Pick::All => crate::ui::tick::Tick::On,
                            Pick::Some => crate::ui::tick::Tick::Part,
                            _ => crate::ui::tick::Tick::Off,
                        },
                        picked,
                    )
                    .a11y_hidden(),
                );
            let tick = if picked {
                tick.cursor(Cursor::Pointer)
                    .on_press(move |s: &mut App, tx: &mut Tx| places::toggle_folder(s, &key, tx))
            } else {
                tick
            };
            let expand = expanded.map(|open| {
                let key = menu.key().clone();
                row()
                    .shrink_by(0.)
                    .gap(S4)
                    .center_y()
                    .role("button")
                    .label(format!(
                        "{project}, {contents}, {}",
                        if open { "expanded" } else { "collapsed" }
                    ))
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        places::expand(s, &key, None, tx);
                    })
                    .child(quiet(s, format!("·  {contents}")))
                    .child(
                        icon(
                            if open {
                                &icons::CHEVRON_DOWN
                            } else {
                                &icons::CHEVRON_RIGHT
                            },
                            S12,
                            p.ink_3,
                        )
                        .a11y_hidden(),
                    )
            });
            let label = std::iter::once(project.as_str())
                .chain(Some(contents.as_str()))
                .chain(expanded.map(|open| if open { "expanded" } else { "collapsed" }))
                .chain(Some(words))
                .chain(note.as_deref())
                .collect::<Vec<_>>()
                .join(", ");
            col()
                .min_w(0.)
                .h(height)
                .key(places::heading_key(*at))
                .children(divider.then(|| el().h(BORDER_LINE).w_full().fill(p.rule)))
                .child(
                    base.h(height - if *divider { BORDER_LINE } else { 0. })
                        .child(tick)
                        .child(folder_words(s, folder))
                        .child(expand.unwrap_or_else(|| {
                            quiet(s, format!("·  {contents}")).help(contents.clone())
                        }))
                        .child(el().grow(1.))
                        .children(
                            menu.destination()
                                .then(|| quiet(s, "goes into").shrink_by(0.)),
                        )
                        .child(menu.trigger(s, &label, *at, on)),
                )
        }
        Line::Chat {
            row: one,
            project,
            at,
            program,
            nested,
        } => {
            let state = match (one.can, one.picked) {
                // The mark beside the title says it already, if there is one.
                (false, _) => one
                    .why
                    .as_deref()
                    .or(one.mark.is_none().then_some("Can’t import")),
                (true, true) => Some("picked"),
                (true, false) => Some("not picked"),
            };
            let waits = matches!(
                one.sub.as_str(),
                rules::places::FIRST | rules::places::CONNECT_FIRST
            );
            let detail = if waits { String::new() } else { one.detail() };
            let spoken = [
                Some(project.as_str()),
                Some(one.title.as_str()),
                state,
                one.mark.as_ref().map(|mark| mark.0.as_str()),
                (one.can && !detail.is_empty()).then_some(detail.as_str()),
                program.then_some(one.harness.as_str()),
                Some(one.when.as_str()),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ");
            let line = base
                .key(chat_key(*at))
                .px(if *nested { S24 } else { S12 })
                .role("checkbox")
                .label(spoken)
                .focusable(true)
                .focus_selected(*at == on)
                .keyboard_focus_only()
                .tab_index(BODY_TAB)
                .child(check(s, one.picked, one.can).a11y_hidden())
                .child(
                    row()
                        .grow(1.)
                        .w(0.)
                        .min_w(0.)
                        .shrink()
                        .gap(S8)
                        .center_y()
                        .child(
                            text(one.title.clone())
                                .font(BODY)
                                .color(if one.can { p.ink } else { p.ink_3 })
                                .nowrap()
                                .min_w(0.)
                                .shrink()
                                .truncate()
                                .help(one.title.clone()),
                        )
                        .children(one.mark.as_ref().map(|mark| chip(s, &mark.0)))
                        .children((!detail.is_empty()).then(|| quiet(s, detail))),
                )
                .children(program.then(|| quiet(s, &one.harness)))
                .child(row().w(S24 * 3.).justify_end().child(quiet(s, &one.when)));
            if one.can {
                let chat = one.chat.clone();
                line.hover(p.sheet_2)
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut App, tx: &mut Tx| toggle(s, &chat, tx))
            } else {
                line.aria_disabled(true)
            }
        }
    }
}
