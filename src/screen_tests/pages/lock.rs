//! A page's lock on its Alfonsos, set from the tab's menu or the command
//! list, and where a press on an Alfonso in the rail goes while a locked
//! page is in front.

use alfonso_core::views::{self, PageAction};
use rune::Runtime;

use super::{Config, assert_saved, command, notice, tab, window};
use crate::screen_tests::menus::{labels, pick, secondary};
use crate::screen_tests::{App, click, rect_of, settle};
use crate::state::FIRST;

/// The tab of the page `id` as drawn: its spoken name and how many parts it
/// is drawn with.
fn tab_drawn(rt: &Runtime<App>, id: &str) -> (String, usize) {
    let elements = rt.elements();
    let key = format!("view-{id}");
    let at = elements
        .iter()
        .position(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
        .expect("the tab is drawn");
    let parts = elements
        .iter()
        .filter(|e| !e.exiting && e.parent == Some(at))
        .count();
    (elements[at].label.clone().unwrap_or_default(), parts)
}

fn tab_menu(rt: &mut Runtime<App>, id: &str) -> Vec<String> {
    let hit = rect_of(rt, &format!("view-{id}")).expect("the tab is drawn");
    secondary(rt, hit);
    labels(rt)
}

fn locked(rt: &Runtime<App>, id: &str) -> bool {
    rt.state.pages.get(id).expect("the page is open").locked
}

/// The Alfonso each group of the page `id` shows in the first window.
fn shows(rt: &Runtime<App>, id: &str) -> Vec<String> {
    let page = rt.state.pages.get(id).expect("the page is open");
    rt.state
        .groups_shown(FIRST, page)
        .into_iter()
        .map(|(_, agent)| agent)
        .collect()
}

/// The first Alfonso on the rail that no group of the page in front shows.
fn not_shown(rt: &Runtime<App>) -> (String, String) {
    let shown = rt.state.shown_agents(FIRST);
    let agent = crate::rail::order(&rt.state.model, None)
        .into_iter()
        .find(|agent| !shown.contains(&agent.id.as_str()))
        .expect("the sample fleet has a Fonso the page doesn't show");
    (agent.id.clone(), agent.name.clone())
}

fn press_rail(rt: &mut Runtime<App>, agent: &str) {
    let hit = rect_of(rt, &format!("rail-{agent}")).expect("the Fonso is on the rail");
    click(rt, hit);
    settle(rt, 3);
}

#[test]
fn locking_from_the_tab_menu_draws_the_lock_and_is_saved() {
    let folder = Config::new();
    let mut rt = window();
    folder.open(&mut rt, false);
    let (name, parts) = tab_drawn(&rt, "Focus");
    assert_eq!(name, "Focus");
    let items = tab_menu(&mut rt, "Focus");
    let reset = items
        .iter()
        .position(|item| item == "Reset to the Focus layout")
        .expect("the menu offers Reset");
    assert_eq!(items[reset + 1], "Lock its Fonsos");
    pick(&mut rt, "Lock its Fonsos");
    assert!(locked(&rt, "Focus"));
    assert_eq!(
        tab_drawn(&rt, "Focus"),
        ("Focus, Fonsos locked".to_string(), parts + 1),
        "the tab draws the lock after its title and says so"
    );
    let saved = assert_saved(&rt, &folder);
    assert!(
        saved
            .views
            .iter()
            .any(|view| view.id == "Focus" && view.locked)
    );

    let mut restarted = window();
    folder.open(&mut restarted, false);
    assert!(
        locked(&restarted, "Focus"),
        "the lock holds after a restart"
    );
    assert_eq!(tab_drawn(&restarted, "Focus").0, "Focus, Fonsos locked");

    let items = tab_menu(&mut rt, "Focus");
    assert!(items.iter().any(|item| item == "Unlock its Fonsos"));
    assert!(!items.iter().any(|item| item == "Lock its Fonsos"));
    pick(&mut rt, "Unlock its Fonsos");
    assert!(!locked(&rt, "Focus"));
    assert_eq!(tab_drawn(&rt, "Focus"), ("Focus".to_string(), parts));
    let saved = assert_saved(&rt, &folder);
    assert!(saved.views.iter().all(|view| !view.locked));
}

#[test]
fn a_rail_press_on_a_locked_page_opens_the_alfonso_on_the_page_used_last() {
    let mut rt = window();
    // A second Focus page between Focus and Chats, so the page used last
    // (Chats) is not the next one in tab order.
    let plus = rect_of(&rt, "new-page").unwrap();
    click(&mut rt, plus);
    super::option(&mut rt, "Focus");
    let second = rt.state.view_of(FIRST).id.clone();
    assert_eq!(rt.state.views()[1].id, second);
    tab(&mut rt, 2);
    let chats = rt.state.view_of(FIRST).id.clone();
    assert_eq!(rt.state.view_of(FIRST).title(), "Chats");
    tab(&mut rt, 0);
    command(&mut rt, PageAction::Lock);
    assert!(locked(&rt, "Focus"));

    // An Alfonso the locked page shows already is focused there.
    let here = shows(&rt, "Focus")[0].clone();
    press_rail(&mut rt, &here);
    assert_eq!(rt.state.view_of(FIRST).id, "Focus");

    let before = (
        rt.state.pages.get("Focus").unwrap().root.clone(),
        shows(&rt, "Focus"),
    );
    let (agent, name) = not_shown(&rt);
    press_rail(&mut rt, &agent);
    assert_eq!(
        (
            rt.state.pages.get("Focus").unwrap().root.clone(),
            shows(&rt, "Focus")
        ),
        before,
        "the locked page's groups are unchanged"
    );
    assert_eq!(
        rt.state.view_of(FIRST).id,
        chats,
        "the page used last opens"
    );
    assert!(shows(&rt, &chats).contains(&agent));
    assert_eq!(rt.state.current_agent(FIRST), Some(agent.as_str()));
    assert!(notice(&rt, &views::locked_notice("Focus", &name, "Chats")));
}

#[test]
fn with_every_page_locked_a_rail_press_opens_a_new_page_that_is_not_locked() {
    let mut rt = window();
    tab(&mut rt, 1);
    command(&mut rt, PageAction::Lock);
    tab(&mut rt, 0);
    command(&mut rt, PageAction::Lock);
    let pages = rt.state.views().len();
    let (agent, name) = not_shown(&rt);
    press_rail(&mut rt, &agent);
    assert_eq!(rt.state.views().len(), pages + 1);
    let page = rt.state.view_of(FIRST);
    assert_eq!(page.title(), name, "the new page is named after the Fonso");
    assert_eq!(
        rt.state.views()[1].id,
        page.id,
        "it follows the page in front"
    );
    assert!(!page.locked);
    assert_eq!(page.template_name(), views::NEW_PAGE_TEMPLATE);
    let id = page.id.clone();
    assert_eq!(shows(&rt, &id), std::slice::from_ref(&agent));
    assert!(notice(&rt, &views::every_page_locked_notice(&name)));
    assert!(locked(&rt, "Focus") && locked(&rt, "Transcripts"));

    // From Fleet, a view without groups, the first page that isn't locked
    // takes the press, as it always has.
    tab(&mut rt, 3);
    assert_eq!(rt.state.view_of(FIRST).id, "Fleet");
    let (other, _) = not_shown(&rt);
    press_rail(&mut rt, &other);
    assert_eq!(rt.state.view_of(FIRST).id, id);
}

#[test]
fn unlocking_gives_the_rail_its_pick_on_the_page_again() {
    let mut rt = window();
    command(&mut rt, PageAction::Lock);
    command(&mut rt, PageAction::Unlock);
    assert!(!locked(&rt, "Focus"));
    let (agent, name) = not_shown(&rt);
    press_rail(&mut rt, &agent);
    assert_eq!(rt.state.view_of(FIRST).id, "Focus");
    assert_eq!(shows(&rt, "Focus"), std::slice::from_ref(&agent));
    assert!(!notice(&rt, &views::locked_notice("Focus", &name, "Chats")));
}
