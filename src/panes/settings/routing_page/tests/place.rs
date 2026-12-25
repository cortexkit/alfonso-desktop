//! When the tabs stand, where a window is on them, and the Advanced tab.

use super::*;
use crate::screen_tests::go_in_history;

fn at(rt: &Runtime<App>) -> &RoutingPlace {
    &views(&rt.state, FIRST).routing
}

fn go_from_list(rt: &mut Runtime<App>, page: Page) {
    in_window(rt, FIRST, move |s, tx| {
        let pane = settings_pane(s, FIRST).unwrap();
        go(s, pane, page, tx);
    });
}

#[test]
fn the_modules_list_stands_alone_until_routing_serves_the_page() {
    let mut rt = read();
    let strip = part(&rt, "tabs");
    let switch = depth_key(pane(&rt, FIRST), Depth::Simple);
    let serve_only_routing = |s: &mut App| {
        let other = wire::module(module(), "running", &[ROUTING]);
        s.data.apply_module_names(wire::names(vec![other]));
    };
    assert!(draws(&rt, &strip) && !draws(&rt, &switch));
    rt.update(move |s, _| serve_only_routing(s));
    settle(&mut rt, 3);
    assert!(!draws(&rt, &strip) && draws(&rt, &switch));
    assert_eq!(key_for(&rt.state, FIRST), Some(super::super::key()));
    assert!(stage(&mut rt, FIRST, STRATEGY, json!("sticky")));
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
}

/// Until its first answer every tab says that it is being read, and a read
/// that fails can be tried again.
#[test]
fn the_tabs_say_that_the_page_is_read_and_offer_to_try_again() {
    let mut rt = unread();
    for tab in Tab::ALL {
        assert!(draws(&rt, &tabs::tab_key(pane(&rt, FIRST), tab)));
    }
    show_tab(&mut rt, Tab::Models);
    assert!(says(&rt, words::READING));
    show_tab(&mut rt, Tab::Tasks);
    assert!(says(&rt, words::READING));
    fail(&mut rt, Failure::Unreachable);
    assert!(says(&rt, words::READ_FAILED));
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    let again = part(&rt, "again");
    click_on(&mut rt, &again);
    assert!(says(&rt, words::READING) && !says(&rt, words::READ_FAILED));
    answer(&mut rt, &sample(PAGE));
    assert!(says(&rt, "Delegated work"));
    let bar = part(&rt, "bar");
    assert!(!draws(&rt, &bar), "there is nothing to save or to say");
}

#[test]
fn a_projects_scope_shows_advanced_alone_with_its_own_draft() {
    let mut rt = read();
    let project = Level::Project("P".into());
    let key = hold_at(&mut rt, project.clone());
    let held = rt.state.data.settings.drafts.get(&key).cloned();
    show_tab(&mut rt, Tab::Models);
    in_window(&mut rt, FIRST, |s, tx| {
        let pane = settings_pane(s, FIRST).unwrap();
        select_level(s, pane, project, tx);
    });
    assert_eq!(shown(&rt.state, FIRST), None);
    let strip = part(&rt, "tabs");
    assert!(!draws(&rt, &strip));
    assert!(!draws(&rt, &depth_key(pane(&rt, FIRST), Depth::Simple)));
    assert_eq!(
        super::super::super::page_depth(&rt.state, FIRST),
        Depth::Expert
    );
    assert_eq!(key_for(&rt.state, FIRST).as_ref(), Some(&key));
    assert_eq!(rt.state.data.settings.drafts.get(&key).cloned(), held);

    // Back under Everywhere the window stays at the same list, and Back
    // retraces both steps to the tab it left.
    in_window(&mut rt, FIRST, |s, tx| {
        let pane = settings_pane(s, FIRST).unwrap();
        select_level(s, pane, Level::User, tx);
    });
    assert_eq!(shown(&rt.state, FIRST), Some(Tab::Advanced));
    go_in_history(&mut rt, false);
    assert_eq!(shown(&rt.state, FIRST), None);
    go_in_history(&mut rt, false);
    assert_eq!(shown(&rt.state, FIRST), Some(Tab::Models));
}

#[test]
fn the_tabs_follow_the_arrow_keys() {
    let mut rt = read();
    let pane = pane(&rt, FIRST);
    let tab_key = |tab| tabs::tab_key(pane, tab);
    rt.update(move |_, tx| tx.focus(tab_key(Tab::Tasks), true));
    settle(&mut rt, 2);
    for (key, tab) in [
        (Key::Right, Tab::Models),
        (Key::End, Tab::Advanced),
        (Key::Right, Tab::Tasks),
        (Key::Left, Tab::Advanced),
        (Key::Home, Tab::Tasks),
    ] {
        push(&mut rt, key);
        assert_eq!(shown(&rt.state, FIRST), Some(tab));
        assert_eq!(focused(&rt), Some(tab_key(tab)), "the tab has the keyboard");
    }
}

#[test]
fn a_tab_and_a_task_are_each_one_step_and_going_back_sends_nothing() {
    let mut rt = read();
    go_from_list(&mut rt, Page::Appearance);
    go_from_list(&mut rt, routing_module());
    assert_eq!(*at(&rt), RoutingPlace::default());
    show_tab(&mut rt, Tab::Models);
    in_window(&mut rt, FIRST, |s, tx| {
        let pane = settings_pane(s, FIRST).unwrap();
        go_to_task(s, pane, SUMMARY, tx);
    });
    assert_eq!(*at(&rt), RoutingPlace::task(SUMMARY));
    assert!(says(&rt, words::ALL_TASKS) && says(&rt, "Chat summaries"));
    let all = part(&rt, task_page::ALL_TASKS);
    click_on(&mut rt, &all);
    assert_eq!(*at(&rt), RoutingPlace::on(Tab::Tasks));
    let task = part(&rt, &tasks::task_part(DELEGATED));
    let card = task.clone();
    rt.update(move |_, tx| tx.scroll_into_view(card));
    settle(&mut rt, 3);
    click_on(&mut rt, &task);
    assert_eq!(*at(&rt), RoutingPlace::task(DELEGATED));

    // The page was read again when it came back into sight.
    rt.update(|s, _| {
        wire::calls(s);
    });
    for place in [
        RoutingPlace::on(Tab::Tasks),
        RoutingPlace::task(SUMMARY),
        RoutingPlace::on(Tab::Models),
        RoutingPlace::on(Tab::Tasks),
    ] {
        go_in_history(&mut rt, false);
        assert_eq!(*at(&rt), place);
        assert_eq!(views(&rt.state, FIRST).page, routing_module());
    }
    go_in_history(&mut rt, false);
    assert_eq!(views(&rt.state, FIRST).page, Page::Appearance);
    for _ in 0..3 {
        go_in_history(&mut rt, true);
    }
    assert_eq!(*at(&rt), RoutingPlace::task(SUMMARY));
    let changes: Vec<_> = asked(&mut rt)
        .into_iter()
        .filter(|query| query.get("change").is_some())
        .collect();
    assert_eq!(changes, Vec::<Value>::new());
}

/// The window keeps its tab and its task while the modules are listed
/// again and while routing restarts. A task that has gone shows them all.
#[test]
fn a_window_keeps_its_place_while_routing_is_away() {
    let mut rt = read();
    rt.update(|s, _| views_mut(s, FIRST).routing = RoutingPlace::task(SUMMARY));
    settle(&mut rt, 3);
    let page = part(&rt, "page");
    rt.update(|s, _| {
        Shown::apply(
            &mut s.data.module_names,
            alfonso_core::wire::health::ModuleNames::forget_providers,
        );
    });
    settle(&mut rt, 3);
    assert!(draws(&rt, &page) && says(&rt, "Chat summaries"));
    let back = rt.state.can_go(FIRST, false);
    routing_serves(&mut rt, false);
    assert!(!draws(&rt, &page));
    routing_serves(&mut rt, true);
    answer(&mut rt, &sample(PAGE));
    assert_eq!(*at(&rt), RoutingPlace::task(SUMMARY));
    assert!(says(&rt, words::ALL_TASKS));
    assert_eq!(rt.state.can_go(FIRST, false), back, "none of it is a step");

    rt.update(|s, _| views_mut(s, FIRST).routing = RoutingPlace::task("gone"));
    settle(&mut rt, 3);
    assert_eq!(shown(&rt.state, FIRST), Some(Tab::Tasks));
    assert!(says(&rt, words::WHO_DOES_WHAT) && !says(&rt, words::ALL_TASKS));
}

/// With the switch at Simple, Advanced shows and takes a change of an
/// Expert setting, on the module's page and on a setting's own. The saved
/// choice stays, and so does another page in another window.
#[test]
fn advanced_shows_every_setting_whatever_the_switch_says() {
    const HOLD: &str = "/accounts/max_hold";
    const HEADS: &str = "/head_agents";
    let mut rt = read();
    rt.update(|s, _| s.panes.settings.depth = Some(Depth::Simple));
    settle(&mut rt, 3);
    show_tab(&mut rt, Tab::Advanced);
    let pick = |rt: &Runtime<App>, path: &str| {
        super::super::super::pages::pick_rows(&rt.state, FIRST)
            .iter()
            .any(|row| row.path() == path)
    };
    assert!(pick(&rt, HOLD) && pick(&rt, HEADS));
    assert!(stage(&mut rt, FIRST, HOLD, json!("7200s")));
    go_from_list(&mut rt, Page::Values(module().into(), HEADS.into()));
    assert!(!draws(&rt, &depth_key(pane(&rt, FIRST), Depth::Simple)));
    assert!(stage(&mut rt, FIRST, HEADS, json!(["head"])));
    assert_eq!(super::super::super::depth(&rt.state), Depth::Simple);

    open_b(&mut rt, Page::Module("aft".into()));
    let depth_in = |which| super::super::super::page_depth(&rt.state, which);
    assert_eq!(depth_in(B), Depth::Simple);
    assert_eq!(depth_in(FIRST), Depth::Expert);

    // Without the page the switch counts here too.
    rt.update(|s, _| {
        s.data.settings.drafts.clear();
        s.data.apply_module_names(wire::names(Vec::new()));
    });
    settle(&mut rt, 3);
    assert_eq!(
        super::super::super::page_depth(&rt.state, FIRST),
        Depth::Simple
    );
}

#[test]
fn a_setting_found_or_named_by_a_link_opens_advanced_at_its_row() {
    let mut rt = read();
    let row = |rt: &Runtime<App>| {
        let own = views(&rt.state, FIRST);
        own.picked.and(own.anchor.clone()).map(|row| row.path)
    };
    show_tab(&mut rt, Tab::Simulation);
    in_window(&mut rt, FIRST, |s, tx| {
        open_at(s, routing_module(), STRATEGY, tx);
    });
    assert_eq!(shown(&rt.state, FIRST), Some(Tab::Advanced));
    assert_eq!(row(&rt).as_deref(), Some(STRATEGY));

    show_tab(&mut rt, Tab::Models);
    rt.update(|s, _| views_mut(s, FIRST).search = "strategy".into());
    settle(&mut rt, 3);
    assert_eq!(shown(&rt.state, FIRST), None, "the matches show instead");
    in_window(&mut rt, FIRST, |s, tx| {
        let pane = settings_pane(s, FIRST).unwrap();
        views_mut(s, FIRST).search.clear();
        let window = s.windows.first_id();
        super::super::super::search_page::setting(s, pane, window, module(), STRATEGY, tx);
    });
    assert_eq!(shown(&rt.state, FIRST), Some(Tab::Advanced));
    assert_eq!(row(&rt).as_deref(), Some(STRATEGY));

    // From the list the page opens at Tasks again, and a link over a
    // setting's own page leads to Advanced.
    go_from_list(&mut rt, routing_module());
    assert_eq!(shown(&rt.state, FIRST), Some(Tab::Tasks));
    go_from_list(&mut rt, Page::Values(module().into(), "/models".into()));
    let crumb = super::super::super::pages::crumb_key(pane(&rt, FIRST), 0);
    click_on(&mut rt, &crumb);
    assert_eq!(shown(&rt.state, FIRST), Some(Tab::Advanced));
}

/// A new customer has no plan yet. Both tabs about plans say so and lead to
/// where one is signed in to.
#[test]
fn a_tab_without_a_plan_says_what_to_do_and_leads_there() {
    use alfonso_core::panes::settings::routing_page::words;
    for (name, said) in [
        ("new-models", words::NO_MODELS),
        ("new-plans", words::NO_SIGN_INS),
    ] {
        let mut rt = super::pictures::scene(name, (1280., 800.));
        assert!(says(&rt, said), "{name}");
        let way = part(&rt, "open-sign-ins");
        assert!(works(&rt, &way), "{name}");
        click_on(&mut rt, &way);
        let shown = &rt.state.windows.first().pages.shown;
        assert_eq!(shown, crate::panes::sign_ins::TITLE, "{name}");
    }
}
