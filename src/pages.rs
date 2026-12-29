//! Page controls: apply core's edits, then move the keyboard and save the window's pages.

use alfonso_core::views::{self, ClosePage, PageAction, PageInfo};
use rune::{El, LiveRegion, Tx};
use rune_kit::Toast;

use crate::shown::Shown;
use crate::state::{App, Which};

pub(crate) mod scenes;

/// How long the line about a closed page stays up.
const NOTICE_SECONDS: f64 = 5.;

/// A notice remains mounted until the one wake scheduled for its deadline.
pub(crate) struct Notice {
    line: String,
    until: f64,
}

/// The shortcut the command list and closed-page notice name on this platform.
pub(crate) fn reopen_key() -> String {
    if cfg!(target_os = "macos") {
        "⇧⌘T".into()
    } else {
        "Ctrl+Shift+T".into()
    }
}

/// Carries out one command on the page showing, from its key, the command
/// list or the tab's menu. Core decides what the list of pages becomes;
/// this moves the keyboard, saves the pages and says what happened.
pub(crate) fn press(s: &mut App, action: PageAction, tx: &mut Tx) {
    if action == PageAction::Reopen && s.pages.can_reopen() {
        crate::panes::sign_ins::leave(s, alfonso_core::sign_ins::state::Close::Place, tx);
    }
    act(s, action, tx);
}

pub(crate) fn act(s: &mut App, action: PageAction, tx: &mut Tx) {
    let key = tx.window_key();
    let acting = s.windows.number(key);
    let shown = s.view_of(key).id.clone();
    match action {
        PageAction::New => crate::panes::commands::open_templates(s, tx.window_key()),
        PageAction::Rename => crate::dialog::rename_page::open(s, tx.window_key()),
        PageAction::Duplicate => {
            let window = &mut *s.windows.get_mut(key).pages;
            if s.pages.duplicate(&shown, window).is_some() {
                s.settle_windows(key);
                changed_view(s, tx);
            }
        }
        PageAction::MoveLeft | PageAction::MoveRight => {
            let by = if action == PageAction::MoveLeft {
                -1
            } else {
                1
            };
            if let Some(to) = moved_to(s, &shown, by) {
                drag(s, key, &shown, to);
            }
        }
        PageAction::Close => {
            let title = s.view_of(key).title().to_string();
            match s.pages.close(&shown, s.windows.pages_mut()) {
                ClosePage::NotPage => {}
                ClosePage::Last => notify(s, views::LAST_PAGE_NOTICE.into(), tx),
                ClosePage::Closed(..) => {
                    let line = views::closed_notice(&title, &reopen_key());
                    s.settle_windows(key);
                    changed_view(s, tx);
                    notify(s, line, tx);
                }
            }
        }
        PageAction::Reopen => {
            if s.pages.reopen(acting, s.windows.pages_mut()).is_some() {
                s.settle_windows(key);
                changed_view(s, tx);
            }
        }
        PageAction::Reset => crate::layout_mode::reset(s, tx),
        PageAction::Lock | PageAction::Unlock => {
            let locked = action == PageAction::Lock;
            let changed = s.edit_page(key, &shown, false, |page| {
                (page.is_page() && page.locked != locked).then(|| page.set_locked(locked))
            });
            if changed.is_some() {
                save(s);
            }
        }
    }
    tx.instant();
}

/// The tab position a page moves to by `by` places, stopping at either end;
/// none for a place, which is no tab.
fn moved_to(s: &App, id: &str, by: isize) -> Option<usize> {
    let pages = s.views().iter().filter(|view| view.is_page()).count();
    let at = s
        .views()
        .iter()
        .position(|view| view.id == id && view.is_page())?;
    Some((at as isize + by).clamp(0, pages as isize - 1) as usize)
}

/// Starts a page from the picked template, filling its new groups from the rail.
pub(crate) fn add(s: &mut App, template: &str, tx: &mut Tx) {
    if made(s, tx.window_key(), template) {
        changed_view(s, tx);
    }
}

/// Starts a page in a scene window before there is a keyboard to move.
pub(crate) fn scene_add(s: &mut App, template: &str) {
    if made(s, crate::state::SCENE, template) {
        s.windows.scene_mut().leave_view();
    }
}

/// Makes a page from `template` after the page the window `key` shows,
/// fills its groups and shows it there.
fn made(s: &mut App, key: Option<&str>, template: &str) -> bool {
    let shown = s.view_of(key).id.clone();
    let Some(id) = s.pages.new_page(&shown, template) else {
        return false;
    };
    let candidates = s.group_candidates();
    s.edit_page(key, &id, false, |page| {
        page.edit_root(|root| root.fill_agents(&candidates))
            .then_some(())
    });
    s.windows.get_mut(key).pages.shown = id;
    s.refresh_views();
    true
}

/// After the page showing changed: nothing of the old page keeps the
/// keyboard, the new one is drawn at once, and the pages are saved.
fn changed_view(s: &mut App, tx: &mut Tx) {
    s.refresh_views();
    s.windows.get_mut(tx.window_key()).leave_view();
    tx.blur();
    tx.instant();
    save(s);
}

/// Renames the page the field was opened for, even if it is no longer showing.
pub(crate) fn rename(s: &mut App, which: impl Which, id: &str, text: &str) {
    let renamed = s.edit_page(which, id, false, |page| {
        let title = views::renamed_title(page, text)?.to_string();
        page.set_title(title);
        Some(())
    });
    if renamed.is_some() {
        save(s);
    }
}

/// Moves page `id` to tab position `to`. Every window stays on the page it
/// shows; a title-tab drag under way in any other window ends, and its
/// release then moves nothing.
pub(crate) fn drag(s: &mut App, key: Option<&str>, id: &str, to: usize) {
    let acting = s.windows.number(key);
    if s.pages.reorder(id, to, acting, s.windows.pages_mut()) {
        for (number, window) in s.windows.numbered_mut() {
            if number != acting {
                *window.tab_drag = rune_kit::shell::TabDragState::new();
            }
        }
        s.settle_windows(key);
        save(s);
    }
}

/// Opens the short menu after showing the tab that was pressed.
pub(crate) fn menu(s: &mut App, id: &str, anchor: String, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).dialog.is_some() {
        return;
    }
    if !s.pages.get(id).is_some_and(|page| page.is_page()) {
        return;
    }
    s.open_view(id, tx);
    open_menu(s, tx.window_key(), anchor);
    tx.instant();
}

fn open_menu(s: &mut App, which: impl Which, anchor: String) {
    let page = s.view_of(which);
    let id = page.id.clone();
    let mut rows = Vec::new();
    let mut separators = Vec::new();
    for group in PageAction::MENU_GROUPS {
        if !rows.is_empty() {
            separators.push(rows.len());
        }
        for &action in group {
            let action = action.on_page(page.locked);
            rows.push(crate::menu::Item {
                label: action.menu_title(page.title(), page.template_name()),
                whole: None,
                destructive: false,
                disabled: false,
                pick: Box::new({
                    let id = id.clone();
                    move |s, tx| act_on(s, &id, action, tx)
                }),
            });
        }
    }
    *s.windows.get_mut(which).menu = Some(
        crate::menu::Opened::new(anchor, "Page commands", rows)
            .separators(separators)
            .bound_to(id, None),
    );
}

/// Carries out a page menu's command on the page it was opened for, even if
/// another window moved it meanwhile; a page that is gone takes nothing.
fn act_on(s: &mut App, id: &str, action: PageAction, tx: &mut Tx) {
    if s.pages.get(id).is_none() {
        return;
    }
    if s.view_of(tx.window_key()).id != id {
        s.open_view(id, tx);
    }
    act(s, action, tx);
}

pub(crate) fn scene_menu(s: &mut App) {
    s.show_page("Fleet");
    let anchor = match *s.frame {
        crate::state::Frame::Own => format!("view-{}", s.view_of(s.windows.first_id()).id),
        crate::state::Frame::Kit => format!("t-{}", s.view_of(s.windows.first_id()).id),
    };
    open_menu(s, s.windows.first_id(), anchor);
}

pub(crate) fn scene_closed(s: &mut App) {
    s.show_page("Transcripts");
    let (id, title) = (
        s.view_of(s.windows.first_id()).id.clone(),
        s.view_of(s.windows.first_id()).title().to_string(),
    );
    if let ClosePage::Closed(..) = s.pages.close(&id, s.windows.pages_mut()) {
        s.refresh_views();
        let line = views::closed_notice(&title, &reopen_key());
        *s.windows.get_mut(s.windows.first_id()).page_toast = Some(Notice {
            line,
            until: NOTICE_SECONDS,
        });
    }
}

pub(crate) fn scene_eight(s: &mut App) {
    s.show_page("Fleet");
    for template in ["Focus", "Transcripts", "Fleet", "Blank", "Focus"] {
        scene_add(s, template);
    }
}

pub(crate) fn scene_long(s: &mut App) {
    s.edit_shown(|page| {
        page.set_title(
            "Observatory rollout coordination across asynchronous release environments".into(),
        )
    });
    s.model.agents.iter_mut().for_each(|agent| {
        agent.name =
            "Observatory Release Coordinator for International Deployment and Operations".into();
    });
    open_menu(
        s,
        s.windows.first_id(),
        format!("view-{}", s.view_of(s.windows.first_id()).id),
    );
    *s.windows.get_mut(s.windows.first_id()).page_toast = Some(Notice {
        line: views::closed_notice(
            "The Observatory Release Notes and Coordinators’ Deployment Workbench",
            &reopen_key(),
        ),
        until: NOTICE_SECONDS,
    });
}

/// Saves the window's pages, except in a script-driven window or a picture
/// run (`--alone`, `--pane`), whose page is changed in memory only. The
/// rail, its line, list and Alfonso saved with them are the first
/// window's. They are kept on the pages only to be written, so setting them
/// draws nothing. The views file keeps the first window's Alfonso, rail and
/// rail list, as every window's record keeps its own.
pub(crate) fn save(s: &mut App) {
    let first = s.windows.first_window();
    let focus = Some(first.focus.clone()).filter(|id| !id.is_empty());
    let (rail_open, rail_list) = (*first.rail_open, first.rail_list.clone());
    let rail_place_rows = Shown::peek(&first.rail_split).rows;
    let looks_only = first.gate.looks_only() || s.run().draws_pictures();
    let pages = Shown::quiet(&mut s.pages);
    pages.focus = focus;
    pages.rail_open = rail_open;
    pages.set_rail_list(rail_list);
    pages.rail_places = s.views_file.rail_places;
    pages.rail_place_rows = rail_place_rows;
    s.views_file.save(pages, looks_only);
}

/// Shows a line at the window's top right for a few seconds and has a
/// screen reader say it. One wake is asked for, at the time it goes.
pub(crate) fn notify(s: &mut App, line: String, tx: &mut Tx) {
    notify_for(s, line, NOTICE_SECONDS, tx);
}

/// [`notify`], for a line that stays up for `seconds`.
pub(crate) fn notify_for(s: &mut App, line: String, seconds: f64, tx: &mut Tx) {
    let until = tx.clock() + seconds;
    tx.wake_at(until);
    tx.announce(line.clone(), LiveRegion::Polite);
    *s.windows.get_mut(tx.window_key()).page_toast = Some(Notice { line, until });
}

/// Takes the line down in the window `which` if it still says `line`.
pub(crate) fn take_notice_down(s: &mut App, which: impl Which, line: &str) {
    let window = s.windows.get_mut(which);
    if Shown::peek(&window.page_toast)
        .as_ref()
        .is_some_and(|notice| notice.line == line)
    {
        *window.page_toast = None;
    }
}

/// Takes the line down when its time has passed; true when it did.
pub(crate) fn expire_notice(s: &mut App, tx: &Tx) -> bool {
    if s.windows
        .get(tx.window_key())
        .page_toast
        .as_ref()
        .is_some_and(|notice| tx.clock() >= notice.until)
    {
        *s.windows.get_mut(tx.window_key()).page_toast = None;
        return true;
    }
    false
}

/// Draws the line over the window, under the title bar.
pub(crate) fn draw_notice(s: &App, which: impl Which, layer: &mut Vec<El>) {
    let line = if s.windows.get(which).work_search.finding_toast() {
        Some(crate::dialog::work::lookup::FINDING)
    } else {
        s.windows
            .get(which)
            .page_toast
            .as_ref()
            .map(|notice| notice.line.as_str())
    };
    if let Some(line) = line {
        layer.push(
            Toast::new("page-notice", line.to_owned())
                .build(&s.kit)
                .w(388.)
                .pin(None, Some(crate::shell::TITLE_BAR + 8.), Some(12.), None)
                .transition(rune::Transition::none())
                .instant_changes(),
        );
    }
}
