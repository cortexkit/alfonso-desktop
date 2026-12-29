//! Add skills directly to the draft, or return to the same search after the
//! Catalog review has confirmed an install.

use std::rc::Rc;

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_editor::lists::{Kind, READING, Served};
use alfonso_core::panes::persona_editor::skill_picker::{self as rules, Choices};
use alfonso_core::wire::projects::review::PackageRef;
use rune::{El, GrowthSpec, Key, KeyEvent, Mods, Tx, col, el, row};

use super::{Opened, key, pick, picker_mut};
use crate::dialog::persona_editor::held_mut;
use crate::dialog::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Hint};
use crate::panes::catalog::review;
use crate::shown::Shown;
use crate::source::catalog_reads::Reading;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{S2, S4, S8, S12};

pub(super) struct Install {
    opening: u64,
    release: PackageRef,
    skill: Served,
}

const KIND: Kind = Kind::Skills;

fn search_key(token: OpeningToken) -> String {
    key(token, KIND, "search")
}

fn row_key(token: OpeningToken, id: &str) -> String {
    key(token, KIND, &format!("skill-{id}"))
}

fn slot(control: &str) -> String {
    format!("{control}-slot")
}

enum Item {
    Head(&'static str),
    Divider,
    Local(Served),
    Catalog(Served, PackageRef),
    ReviewNote,
}

impl Item {
    fn key(&self, token: OpeningToken) -> String {
        match self {
            Self::Local(skill) | Self::Catalog(skill, _) => slot(&row_key(token, &skill.id)),
            Self::Head(words) => key(token, KIND, words),
            Self::Divider => key(token, KIND, "divider"),
            Self::ReviewNote => key(token, KIND, "review-note"),
        }
    }

    fn draw(&self, s: &InWindow, token: OpeningToken) -> El {
        let p = &s.palette;
        let window = s.id();
        match self {
            Self::Head(words) => pick::words(*words, pick::NAME, p.ink)
                .role("heading")
                .label(*words)
                .pb(S4),
            // The list drops a row's margins, so the space is inside the row.
            Self::Divider => col()
                .w_full()
                .pt(S8)
                .pb(S12)
                .child(el().w_full().h(1.).fill(p.control_rule)),
            Self::ReviewNote => pick::words(rules::REVIEW_NOTE, pick::SUMMARY, p.ink_3)
                .min_w(0.)
                .wrap()
                .pt(S4),
            Self::Local(skill) => {
                let id = skill.id.clone();
                skill_row(s, token, skill, rules::ADD, move |s, tx| {
                    add(s, window, token, &id, tx)
                })
            }
            Self::Catalog(skill, release) => {
                let release = release.clone();
                skill_row(s, token, skill, rules::GET_AND_ADD, move |s, tx| {
                    get(s, window, token, &release, tx)
                })
            }
        }
    }
}

fn choices<'a>(s: &'a App, window: WindowId, opened: &Opened) -> Choices<'a> {
    let catalog = &s.data.cloud_catalog;
    let packages = if catalog.list == Reading::Failed {
        &[]
    } else {
        catalog.packages.as_deref().unwrap_or_default()
    };
    let Some(editor) = pick::editor(s, window, opened.token) else {
        return Choices {
            local: Vec::new(),
            catalog: Vec::new(),
        };
    };
    rules::choices(
        &editor.lists,
        &editor.inputs.offered,
        packages,
        catalog.installed.as_ref(),
        &opened.query,
    )
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let token = opened.token;
    let p = &s.palette;
    let window = s.id();
    let Choices { local, catalog } = choices(s, window, opened);
    let have_rows = !local.is_empty() || !catalog.is_empty();
    let mut list = col()
        .key(key(token, KIND, "offer"))
        .w_full()
        .min_w(0.)
        .grow(1.)
        .scroll(rune::ScrollSpec::default())
        .pt(pick::LIST_ABOVE)
        .pb(S8);
    let note = |words| pick::words(words, pick::SUMMARY, p.ink_3).min_w(0.).wrap();
    let mut waiting = false;
    if let Some(editor) = pick::editor(s, window, token) {
        if editor.inputs_read.failed() {
            list = list
                .child(note(KIND.unread()))
                .child(row().pb(S8).child(pick::try_again(
                    s,
                    opened,
                    editor.inputs_read.can_retry(),
                )));
        } else if editor.inputs_read.reading() && local.is_empty() {
            waiting = true;
            list = list.child(note(READING));
        }
    }
    if have_rows {
        let mut items = Vec::new();
        if !local.is_empty() {
            items.push(Item::Head(rules::ON_THIS_COMPUTER));
            items.extend(local.into_iter().cloned().map(Item::Local));
        }
        if !catalog.is_empty() {
            if !items.is_empty() {
                items.push(Item::Divider);
            }
            items.push(Item::Head(rules::FROM_CATALOG));
            items.extend(catalog.into_iter().map(|package| {
                Item::Catalog(
                    rules::catalog_entry(package),
                    PackageRef {
                        package: package.name.clone(),
                        version: package.version.clone(),
                    },
                )
            }));
            items.push(Item::ReviewNote);
        }
        let items = Rc::new(items);
        let keys = items.clone();
        list = list.child(
            col()
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    items.len(),
                    pick::ENTRY_HEIGHT,
                    move |_: &App, at| keys[at].key(token).into(),
                    move |s: &App, at| items[at].draw(&InWindow::new(s, window), token),
                )
                .virtual_rows_version((
                    Shown::version(&s.window().dialog),
                    Shown::version(&s.window().covered_dialogs),
                    Shown::version(&s.data.cloud_catalog),
                )),
        );
    }
    let held = &s.data.cloud_catalog;
    if held.list == Reading::Failed
        || held
            .installed
            .as_ref()
            .is_some_and(|answer| answer.read().is_none())
    {
        list = list.child(note(rules::CATALOG_UNREAD));
    } else if held.packages.is_none() || held.installed.is_none() {
        waiting = true;
    }
    if !have_rows
        && !waiting
        && !pick::editor(s, window, token).is_some_and(|editor| editor.inputs_read.failed())
    {
        list = list.child(note(KIND.no_match()).key(key(token, KIND, "empty")));
    }
    let mut foot = Foot::new([] as [Hint; 0]);
    foot.hide_escape_hint();
    let done = "Done";
    let (_, width) = action::draw(p, done, Weight::Primary, Size::Form, None, pick::BUTTON_MAX);
    foot.actions.push(FootAction::fixed(
        crate::ui::pressable(
            action::button(p, done, Weight::Primary, Size::Form, true).tab_index(BODY_TAB),
            crate::dialog::close_pressed,
        ),
        width,
    ));
    Frame {
        width: pick::WIDTH,
        label: KIND.picker_title().into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head: Head::new(s, KIND.picker_title()),
        body: col()
            .key(key(token, KIND, "picker"))
            .w_full()
            .min_w(0.)
            .h(pick::BODY_HEIGHT + 48.)
            .px(pick::INSET)
            .pt(pick::INSET)
            .child(pick::search_field(s, opened))
            .child(list),
        foot,
    }
}

fn skill_row(
    s: &InWindow,
    token: OpeningToken,
    skill: &Served,
    button: &str,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .h(pick::ENTRY_HEIGHT)
        .center_y()
        .gap(S12)
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S2)
                .child(
                    pick::words(skill.title.clone(), pick::NAME, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .children(
                    skill
                        .summary
                        .clone()
                        .filter(|summary| !summary.is_empty())
                        .map(|summary| {
                            pick::words(summary, pick::SUMMARY, p.ink_3)
                                .min_w(0.)
                                .shrink()
                                .wrap_anywhere()
                                .max_lines(if skill.local { 1 } else { 2 })
                        }),
                )
                .children(skill.local.then(|| {
                    pick::words(rules::LOCAL_FILE, pick::SUMMARY, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                })),
        )
        .child(crate::ui::pressable(
            action::button(p, button, Weight::Plain, Size::Form, true)
                .key(row_key(token, &skill.id))
                .label(format!("{button}: {}", skill.title))
                .tab_index(BODY_TAB),
            press,
        ))
}

fn add(s: &mut App, window: WindowId, token: OpeningToken, id: &str, tx: &mut Tx) {
    if tx.key_repeat() || picker_mut(s, window, token, KIND).is_none() {
        return;
    }
    let Some(editor) = held_mut(s, window, token) else {
        return;
    };
    if editor
        .lists
        .add(KIND, &[id.to_owned()], &editor.inputs.offered)
    {
        crate::ui::focus(tx, search_key(token));
    }
}

fn get(s: &mut App, window: WindowId, token: OpeningToken, release: &PackageRef, tx: &mut Tx) {
    let Some(Dialog::PersonaLists(opened)) = s.windows.get(window).dialog.as_ref() else {
        return;
    };
    if opened.token != token || opened.kind != KIND || tx.key_repeat() {
        return;
    }
    let Some(package) = choices(s, window, opened)
        .catalog
        .into_iter()
        .find(|package| package.name == release.package && package.version == release.version)
    else {
        return;
    };
    let skill = rules::catalog_entry(package);
    let Some(opening) = review::open_skill(s, search_key(token), release.clone(), tx) else {
        return;
    };
    let window = s.windows.get_mut(window);
    if let Some((Dialog::PersonaLists(picker), _)) = window.covered_dialogs.last_mut() {
        picker.install = Some(Install {
            opening,
            release: release.clone(),
            skill,
        });
    }
}

/// A receipt can change only the draft still underneath the review that
/// requested it. Closing either dialog abandons the add, not the install.
pub(crate) fn finish_install(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = review::opened(s, window) else {
        return false;
    };
    if opened.dialog.approved().is_none()
        || crate::source::catalog_reads::persona_inventory(s).is_none()
    {
        return false;
    }
    let Some((Dialog::PersonaLists(picker), _)) = s.windows.get(window).covered_dialogs.last()
    else {
        return false;
    };
    let Some(install) = picker
        .install
        .as_ref()
        .filter(|install| install.opening == opened.opening_id())
    else {
        return false;
    };
    let attempt = opened
        .dialog
        .attempt_key()
        .and_then(|key| s.data.cloud_catalog.reviews.attempts.get(key));
    if !rules::confirmed(
        &install.release,
        attempt,
        s.data.cloud_catalog.installed.as_ref(),
    ) {
        return false;
    }
    let token = picker.token;
    let skill = install.skill.clone();
    if let Some(editor) = held_mut(s, window, token) {
        rules::add_confirmed(&mut editor.lists, skill.clone());
        // The Catalog title can draw the added skill before the Add list
        // next names it. Prefer whatever Agent Coordination already supplied.
        if !editor
            .inputs
            .names
            .skills
            .iter()
            .any(|row| row.id == skill.id)
        {
            editor.inputs.names.skills.push(skill);
        }
    }
    if let Some((Dialog::PersonaLists(picker), _)) =
        s.windows.get_mut(window).covered_dialogs.last_mut()
    {
        picker.install = None;
    }
    crate::dialog::close_now(s, tx);
    true
}

pub(in crate::dialog) fn key_pressed(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || !matches!(ev.key, Key::Up | Key::Down) {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(Dialog::PersonaLists(opened)) = s.windows.get(window).dialog.as_ref() else {
        return false;
    };
    if opened.kind != KIND {
        return false;
    }
    let token = opened.token;
    let Choices { local, catalog } = choices(s, window, opened);
    let rows: Vec<_> = local
        .iter()
        .map(|one| row_key(token, &one.id))
        .chain(catalog.iter().map(|one| row_key(token, &one.name)))
        .collect();
    if rows.is_empty() {
        return false;
    }
    let at = rows
        .iter()
        .position(|row| Some(row.as_str()) == tx.focused());
    let next = match (at, &ev.key) {
        (Some(0), Key::Up) => {
            crate::ui::focus(tx, search_key(token));
            return true;
        }
        (Some(at), Key::Up) => at - 1,
        (Some(at), _) => (at + 1).min(rows.len() - 1),
        (None, Key::Up) => rows.len() - 1,
        (None, _) => 0,
    };
    let control = rows[next].clone();
    tx.scroll_into_view_in(key(token, KIND, "offer"), slot(&control));
    crate::ui::focus_when_shown(tx, control);
    true
}
