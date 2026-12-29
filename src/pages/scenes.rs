//! Pictures of a page whose Alfonsos are locked: the tab's menu on an
//! unlocked and on a locked page, the locked page's tab, a press in the
//! rail that a locked page turned away, to another page or to a new one,
//! and the same with long titles and names. Also ten pages, more than the
//! title bar has room for, and the list behind the button that says so.

use alfonso_core::views::PageInfo;

use super::{NOTICE_SECONDS, Notice, open_menu};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("pg-lock-menu", lock_menu),
    ("pg-locked", locked),
    ("pg-unlock-menu", unlock_menu),
    ("pg-lock-elsewhere", elsewhere),
    ("pg-lock-new-page", new_page),
    ("pg-lock-long", long),
    ("pg-ten", ten),
    ("pg-ten-first", ten_first),
    ("pg-ten-list", ten_list),
];

/// The tab menu of the Focus page, which is not locked.
fn lock_menu(s: &mut App) {
    s.show_page("Focus");
    menu(s);
}

/// The Focus page with its Alfonsos locked, its tab showing the lock.
fn locked(s: &mut App) {
    s.show_page("Focus");
    lock(s, &["Focus"]);
}

/// The tab menu of the locked Focus page, which offers to unlock it.
fn unlock_menu(s: &mut App) {
    locked(s);
    menu(s);
}

/// A press on an Alfonso the locked Focus page doesn't show: it opens in
/// Chats, the next page with groups, which says so.
fn elsewhere(s: &mut App) {
    s.show_page("Focus");
    lock(s, &["Focus"]);
    let agent = alf(s);
    press(s, &agent);
}

/// The same press with Chats locked too: a new page opens for the Alfonso.
fn new_page(s: &mut App) {
    s.show_page("Focus");
    lock(s, &["Focus", "Transcripts"]);
    let agent = alf(s);
    press(s, &agent);
}

/// A locked page whose title is too long for the tab strip, and the notice
/// for a press it turned away naming it and an Alfonso at length.
fn long(s: &mut App) {
    s.show_page("Focus");
    let agent = alf(s);
    s.edit_shown(|page| {
        page.set_title(
            "Observatory rollout coordination across asynchronous release environments".into(),
        )
    });
    for each in s.model.agents.iter_mut() {
        each.name =
            "Observatory Release Coordinator for International Deployment and Operations".into();
    }
    lock(s, &["Focus"]);
    press(s, &agent);
}

/// Ten pages, with the last one in front.
fn ten(s: &mut App) {
    super::scene_eight(s);
    for template in ["Transcripts", "Blank"] {
        super::scene_add(s, template);
    }
}

/// The same with the first one in front.
fn ten_first(s: &mut App) {
    ten(s);
    s.show_page("Focus");
}

/// The list of all ten under the button for the hidden ones.
fn ten_list(s: &mut App) {
    ten(s);
    let window = s.windows.first_id();
    let list = crate::shell::pages_list(s, window);
    *s.windows.get_mut(window).menu = Some(list);
}

/// Locks the pages made from these templates.
fn lock(s: &mut App, templates: &[&str]) {
    let ids: Vec<String> = s
        .views()
        .iter()
        .filter(|page| page.is_page() && templates.contains(&page.template_name()))
        .map(|page| page.id.clone())
        .collect();
    let window = s.windows.first_id();
    for id in ids {
        s.edit_page(window, &id, false, |page| {
            page.set_locked(true);
            Some(())
        });
    }
}

/// Opens the shown page's tab menu.
fn menu(s: &mut App) {
    let id = s.view_of(s.windows.first_id()).id.clone();
    let anchor = match *s.frame {
        crate::state::Frame::Own => format!("view-{id}"),
        crate::state::Frame::Kit => format!("t-{id}"),
    };
    open_menu(s, s.windows.first_id(), anchor);
}

/// Alma, an Alfonso the Focus page doesn't show, by its id.
fn alf(s: &App) -> String {
    s.model
        .agents
        .iter()
        .find(|agent| agent.name == "Alma")
        .or(s.model.agents.last())
        .expect("the sample fleet has Fonsos")
        .id
        .clone()
}

/// Presses `agent` in the rail and leaves up the notice the window shows
/// for it.
fn press(s: &mut App, agent: &str) {
    if let Some(line) = s.scene_show_alfonso(agent) {
        *s.windows.get_mut(s.windows.first_id()).page_toast = Some(Notice {
            line,
            until: NOTICE_SECONDS,
        });
    }
}
