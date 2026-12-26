use super::*;
use crate::views::{Axis, ClosePage, Component, WindowPages, remove_group};

#[test]
fn rail_group_uses_the_invoking_windows_effective_alfonsos_in_reading_order() {
    let mut pages = Pages::initial(None);
    let focus = pages.get_mut("Focus").unwrap();
    let first = focus.root.groups()[0].0;
    focus.edit_root(|root| root.set_agent(first, "x"));
    let mut a = WindowChoices::default();
    a.for_page("Focus").picks.insert(first, "y".into());
    let b = WindowChoices::default();

    let remove_y = resolve_rail_group(&pages, "Focus", &a, "y", |_| true).unwrap();
    assert_eq!(remove_y.action, RailGroupAction::Remove(first));
    assert_eq!(
        WindowRailAction::Group(remove_y).label("Y"),
        "Remove Y’s group from this page"
    );
    let add_x = resolve_rail_group(&pages, "Focus", &a, "x", |_| true).unwrap();
    assert_eq!(add_x.action, RailGroupAction::Add);
    assert_eq!(
        WindowRailAction::Group(add_x.clone()).label("X"),
        "Add X to this page as a group"
    );
    let second = pages
        .get_mut("Focus")
        .unwrap()
        .add_group(first, "x", Axis::Row)
        .unwrap();
    assert_eq!(add_x.target(&pages).unwrap().id, "Focus");
    assert_eq!(
        add_x.action,
        RailGroupAction::Add,
        "a bound Add never turns into Remove"
    );

    let remove_x = resolve_rail_group(&pages, "Focus", &b, "x", |_| true).unwrap();
    assert_eq!(remove_x.action, RailGroupAction::Remove(first));
    assert!(remove_x.target(&pages).is_some());
    let focus = pages.get_mut("Focus").unwrap();
    assert!(focus.edit_root(|root| remove_group(root, first)));
    assert_eq!(focus.root.groups(), [(second, "x".into())]);
    assert!(remove_x.target(&pages).is_none());
    let only = resolve_rail_group(&pages, "Focus", &b, "x", |_| true).unwrap();
    assert_eq!(only.action, RailGroupAction::Remove(second));
    assert!(
        only.target(&pages).is_none(),
        "cannot remove the only group"
    );
}

#[test]
fn rail_group_fallback_binds_the_first_tab_with_a_group_until_it_is_closed() {
    let mut pages = Pages::initial(None);
    let chosen = pages
        .views()
        .iter()
        .find(|page| page.is_page() && !page.root.groups().is_empty())
        .unwrap()
        .id
        .clone();
    let group = pages.get(&chosen).unwrap().root.groups()[0].0;
    pages
        .get_mut(&chosen)
        .unwrap()
        .edit_root(|root| root.set_agent(group, "y"));
    let empty = pages.new_page(&chosen, "Blank").unwrap();
    pages
        .get_mut(&empty)
        .unwrap()
        .install_root(Node::pane(1, Component::Empty), true);
    let mut a = WindowPages::<(), (), ()>::new(empty.clone());
    let before = resolve_rail_group(&pages, &empty, &a.choices, "y", |_| true).unwrap();
    assert_eq!(before.page, chosen);
    assert_eq!(before.action, RailGroupAction::Remove(group));
    let add = resolve_rail_group(&pages, &empty, &a.choices, "x", |_| true).unwrap();
    let last_tab = pages.views().iter().filter(|page| page.is_page()).count() - 1;
    assert!(pages.reorder(&chosen, last_tab, 1, [(1, &mut a)]));
    assert_eq!(add.target(&pages).unwrap().id, chosen);
    assert!(matches!(
        pages.close(&chosen, [(1, &mut a)]),
        ClosePage::Closed(..)
    ));
    assert!(add.target(&pages).is_none());
}

#[test]
fn rail_without_a_tab_group_has_new_window_but_no_group_row() {
    let mut pages = Pages::initial(None);
    let tabs: Vec<_> = pages
        .views()
        .iter()
        .filter(|p| p.is_page())
        .map(|p| p.id.clone())
        .collect();
    for tab in tabs {
        pages
            .get_mut(&tab)
            .unwrap()
            .install_root(Node::pane(1, Component::Empty), true);
    }
    let agent = crate::dnd::test_agent();
    let group = resolve_rail_group(
        &pages,
        "Focus",
        &WindowChoices::default(),
        &agent.id,
        |_| true,
    );
    assert_eq!(group, None);
    let rows = window_rail(
        &agent,
        group.clone(),
        false,
        true,
        0,
        Zone::Utc,
        ([], |_| String::new()),
    );
    assert_eq!(rows[1], Row::Command(WindowRailAction::OpenInNewWindow));
    // The same menu without that row where the app can't open a window.
    let mut one_window = rows.clone();
    one_window.remove(1);
    assert_eq!(
        window_rail(
            &agent,
            group,
            false,
            false,
            0,
            Zone::Utc,
            ([], |_| String::new())
        ),
        one_window
    );
    assert_eq!(
        WindowRailAction::OpenInNewWindow.label(&agent.name),
        "Open in a new window"
    );
    assert!(!rows.iter().any(|row| matches!(
        row,
        Row::Command(WindowRailAction::Group(_))
            | Row::Command(WindowRailAction::Agent(RailAction::ToggleGroup))
    )));
}
