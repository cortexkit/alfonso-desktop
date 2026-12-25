use super::*;
use crate::history::Place;

const FOCUS: &str = "Focus";
const A: u64 = 10;
const B: u64 = 20;

fn window(id: &str) -> WindowPages {
    WindowPages::new(id.to_string())
}

fn place(id: &str) -> Place {
    Place {
        view: id.to_string(),
        groups: vec![],
        tabs: vec![],
        focus: String::new(),
        dialogs: vec![],
        settings: None,
        analytics: None,
    }
}

fn drag(page: &str) -> Option<PageDrag<()>> {
    Some(PageDrag {
        page: page.to_string(),
        drag: (),
    })
}

#[test]
fn legacy_page_ids_are_seeded_from_both_lists_and_survive_a_restart() {
    let legacy = serde_json::json!({
        "pages": true,
        "views": [{ "name": "page-7", "template": "Focus", "root": focus() }],
        "closed_pages": [{ "page": { "name": "page-11", "template": "Blank", "root": blank() }, "at": 1 }],
    });
    let mut pages = Pages::initial(Some(Pages::from_text(&legacy.to_string()).unwrap()));
    let mut a = window("page-7");
    assert_eq!(pages.next_page_id(), 12);
    assert!(pages.reopen(A, [(A, &mut a)]).is_none());
    let made = pages.new_page(&a.shown, "Blank").unwrap();
    assert_eq!(made, "page-12");
    assert!(matches!(
        pages.close(&made, [(A, &mut a)]),
        ClosePage::Closed(..)
    ));
    let saved = pages.to_text().unwrap();
    let json: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(json["next_page_id"], 13);
    assert!(json.get("closed_pages").is_none());

    let mut pages = Pages::initial(Some(Pages::from_text(&saved).unwrap()));
    assert!(pages.reopen(A, [(A, &mut a)]).is_none());
    assert_eq!(
        pages.new_page(&a.shown, "Blank").as_deref(),
        Some("page-13")
    );
    assert_eq!(
        pages.duplicate("page-7", &mut a).as_deref(),
        Some("page-14")
    );
    assert_eq!(pages.next_page_id(), 15);
}

#[test]
fn a_low_numbered_legacy_root_resets_without_reusing_the_templates_ids() {
    let legacy = serde_json::json!({
        "pages": true,
        "views": [{"name": FOCUS, "customized": true, "root": blank()}],
    });
    let mut pages = Pages::initial(Some(Pages::from_text(&legacy.to_string()).unwrap()));
    assert_eq!(pages.get(FOCUS).unwrap().next_node_id(), 3);
    let mut a = window(FOCUS);
    assert!(pages.reset(FOCUS, A, |_| true, &[], [(A, &mut a)]));
    let page = pages.get_mut(FOCUS).unwrap();
    let restored = page.root.clone();
    let new = page.split_pane(4, Axis::Row).unwrap();
    assert_eq!(new, restored.max_id() + 1);
    for (id, component) in restored.panes() {
        assert!(
            page.root.panes().contains(&(id, component)),
            "Reset must not renumber restored panes"
        );
    }
    assert_eq!(page.root.groups(), restored.groups());
    assert!(page.edit_root(|root| root.close(new)));

    let saved = pages.to_text().unwrap();
    let mut pages = Pages::initial(Some(Pages::from_text(&saved).unwrap()));
    let page = pages.get_mut(FOCUS).unwrap();
    assert_eq!(page.split_pane(4, Axis::Row), Some(new + 1));
    page.install_root(restored, false);
    assert_eq!(
        page.next_node_id(),
        new + 2,
        "installing a lower root cannot rewind allocation"
    );
}

#[test]
fn duplicate_close_and_reopen_keep_each_windows_own_choices() {
    let mut pages = Pages::initial(None);
    let group = pages.get(FOCUS).unwrap().root.groups()[0].0;
    pages
        .get_mut(FOCUS)
        .unwrap()
        .edit_root(|root| root.set_agent(group, "default"));
    let mut a = window(FOCUS);
    let mut b = window(FOCUS);
    for (window, agent, tab) in [
        (&mut a, "a", Component::Work),
        (&mut b, "b", Component::Artifacts),
    ] {
        let choices = window.choices.for_page(FOCUS);
        choices.picks.insert(group, agent.into());
        choices.tabs.insert(4, tab);
    }
    let copy = pages.duplicate(FOCUS, &mut a).unwrap();
    assert_eq!(a.choices.get(&copy), a.choices.get(FOCUS));
    assert!(b.choices.get(&copy).is_none());
    let source = pages.get(FOCUS).unwrap();
    let copied = pages.get(&copy).unwrap();
    assert_eq!(copied.root, source.root);
    assert_eq!(copied.next_node_id(), source.next_node_id());
    assert_eq!(copied.root.groups(), [(group, "default".into())]);
    assert_eq!(
        PageChoices::default().shown_tab(&copied.root, 4),
        Some(Component::Chat)
    );

    let (a_picks, b_picks) = (a.choices.get(FOCUS).cloned(), b.choices.get(FOCUS).cloned());
    a.history.note(place(FOCUS));
    a.history.note(place(&copy));
    b.history.note(place(&copy));
    b.history.note(place(FOCUS));
    assert_eq!(b.history.back(place(FOCUS)), Some(place(&copy)));
    a.title_drag = Some(());
    b.title_drag = Some(());
    assert!(matches!(
        pages.close(FOCUS, [(A, &mut a), (B, &mut b)]),
        ClosePage::Closed(..)
    ));
    assert_eq!(
        (a.shown.as_str(), b.shown.as_str()),
        (copy.as_str(), copy.as_str())
    );
    assert!(a.choices.get(FOCUS).is_none() && b.choices.get(FOCUS).is_none());
    assert!(!a.history.can_go_back() && !b.history.can_go_forward());
    assert!(a.title_drag.is_none() && b.title_drag.is_none());
    assert_eq!(
        pages.reopen(A, [(A, &mut a), (B, &mut b)]).as_deref(),
        Some(FOCUS)
    );
    assert_eq!((a.shown.as_str(), b.shown.as_str()), (FOCUS, copy.as_str()));
    assert_eq!(a.choices.get(FOCUS), a_picks.as_ref());
    assert_eq!(b.choices.get(FOCUS), b_picks.as_ref());
    assert!(
        !a.history.can_go_back() && !b.history.can_go_forward(),
        "reopen does not revive history"
    );
}

#[test]
fn reorder_keeps_selection_and_history_but_cancels_the_other_title_drag() {
    let mut pages = Pages::initial(None);
    let mut a = window(FOCUS);
    let mut b = window("Transcripts");
    b.history.note(place(FOCUS));
    b.history.note(place("Transcripts"));
    a.title_drag = Some(());
    b.title_drag = Some(());
    assert!(pages.reorder(FOCUS, 2, A, [(A, &mut a), (B, &mut b)]));
    assert_eq!(page_ids(pages.views()), ["Transcripts", "Fleet", FOCUS]);
    assert_eq!((a.shown.as_str(), b.shown.as_str()), (FOCUS, "Transcripts"));
    assert_eq!(b.history.back(place("Transcripts")), Some(place(FOCUS)));
    assert!(a.title_drag.is_some() && b.title_drag.is_none());
}

#[test]
fn shape_edit_drops_other_windows_undo_redo_and_drags_even_off_page() {
    let mut pages = Pages::initial(None);
    let page = pages.get_mut(FOCUS).unwrap();
    let mut a = window(FOCUS);
    let mut b = window("Fleet");
    let mut history = LayoutHistory::default();
    for _ in 0..2 {
        let before = LayoutSnapshot::new(page);
        page.split_pane(4, Axis::Row).unwrap();
        history.record(before, page);
    }
    assert!(history.take(false, page, &mut PageChoices::default(), |_| true));
    assert!(history.can_take(false) && history.can_take(true));
    b.layouts.insert(FOCUS.into(), history);
    b.layouts.insert("Fleet".into(), LayoutHistory::default());
    a.layouts.insert(FOCUS.into(), LayoutHistory::default());
    a.gap_drag = drag(FOCUS);
    b.gap_drag = drag(FOCUS);
    b.pane_drag = drag(FOCUS);

    let before = page.root.clone();
    assert!(page.edit_root(|root| root.set_chat_detail(4, Default::default())));
    reconcile_page_edit(page, &before, A, [(A, &mut a), (B, &mut b)]);
    assert!(b.layouts[FOCUS].can_take(false) && b.layouts[FOCUS].can_take(true));
    assert!(b.pane_drag.is_some() && b.gap_drag.is_some());

    let before = page.root.clone();
    let group = page.root.groups()[0].0;
    page.add_group(group, "new", Axis::Row).unwrap();
    assert!(
        before
            .panes()
            .iter()
            .all(|pane| page.root.panes().contains(pane))
    );
    reconcile_page_edit(page, &before, A, [(A, &mut a), (B, &mut b)]);
    assert!(!b.layouts.contains_key(FOCUS));
    assert!(b.layouts.contains_key("Fleet") && b.pane_drag.is_none() && b.gap_drag.is_none());
    assert!(a.layouts.contains_key(FOCUS) && a.gap_drag.is_some());
}

#[test]
fn reset_undo_restores_returning_choices_and_keeps_a_tab_chosen_after_reset() {
    let mut pages = Pages::initial(None);
    let page = pages.get_mut(FOCUS).unwrap();
    let first = page.root.groups()[0].0;
    page.edit_root(|root| root.set_agent(first, "default"));
    let returning = page
        .add_group(first, "returning default", Axis::Row)
        .unwrap();
    let tabbed = page
        .root
        .group_panes(returning)
        .into_iter()
        .find(|(_, component)| *component == Component::Chat)
        .unwrap()
        .0;
    let next_id = page.next_node_id();
    let mut a = window(FOCUS);
    let mut b = window(FOCUS);
    a.choices.for_page(FOCUS).picks.extend([
        (first, "shown".into()),
        (returning, "returning pick".into()),
    ]);
    a.choices
        .for_page(FOCUS)
        .tabs
        .extend([(4, Component::Artifacts), (tabbed, Component::Artifacts)]);
    b.choices
        .for_page(FOCUS)
        .picks
        .insert(first, "other".into());
    b.choices.for_page(FOCUS).tabs.insert(4, Component::Work);
    b.layouts.insert(FOCUS.into(), LayoutHistory::default());
    b.history.note(place("Fleet"));
    b.history.note(place(FOCUS));
    assert!(pages.reset(
        FOCUS,
        A,
        |_| true,
        &["candidate".into()],
        [(A, &mut a), (B, &mut b)]
    ));
    assert!(b.history.can_go_back() && b.shown == FOCUS);
    assert!(a.choices.get(FOCUS).is_none() && b.choices.get(FOCUS).is_none());
    assert!(!b.layouts.contains_key(FOCUS));

    let page = pages.get_mut(FOCUS).unwrap();
    assert_eq!(page.root.groups(), [(first, "shown".into())]);
    assert_eq!(
        page.root.panes().iter().find(|(id, _)| *id == 4),
        Some(&(4, Component::Chat))
    );
    a.choices.for_page(FOCUS).tabs.insert(4, Component::Work);
    let choices = a.choices.for_page(FOCUS);
    assert!(
        a.layouts
            .get_mut(FOCUS)
            .unwrap()
            .take(false, page, choices, |_| true)
    );
    assert_eq!(
        choices.shown_agent(&page.root, first, |_| true),
        Some("shown")
    );
    assert_eq!(
        choices.shown_agent(&page.root, returning, |_| true),
        Some("returning pick")
    );
    assert_eq!(choices.shown_tab(&page.root, 4), Some(Component::Work));
    assert_eq!(
        choices.shown_tab(&page.root, tabbed),
        Some(Component::Artifacts)
    );
    assert_eq!(
        page.root.groups()[1].1,
        "returning default",
        "the pick never changes the shared default"
    );
    assert_eq!(page.next_node_id(), next_id);
    assert!(
        a.layouts
            .get_mut(FOCUS)
            .unwrap()
            .take(true, page, choices, |_| true)
    );
    assert_eq!(page.next_node_id(), next_id);
    assert_eq!(choices.shown_tab(&page.root, 4), Some(Component::Work));
    assert!(!choices.tabs.contains_key(&tabbed));
}

#[test]
fn same_shape_reset_fills_in_order_without_using_a_hidden_pick_or_clearing_undo() {
    let id = "Transcripts";
    let mut pages = Pages::initial(None);
    let page = pages.get_mut(id).unwrap();
    let groups = page.root.groups();
    page.edit_root(|root| {
        root.set_agent(groups[0].0, "x");
        root.set_agent(groups[1].0, "z");
    });
    let mut a = window(id);
    let mut b = window(id);
    a.choices.for_page(id).picks.extend([
        (groups[0].0, "y".into()),
        (groups[1].0, "not listed".into()),
    ]);
    b.choices.for_page(id).picks.insert(groups[0].0, "b".into());
    b.layouts.insert(id.into(), LayoutHistory::default());
    b.gap_drag = drag(id);
    assert!(pages.reset(
        id,
        A,
        |agent| agent == "y",
        &["fourth".into(), "x".into()],
        [(A, &mut a), (B, &mut b)]
    ));
    let shown: Vec<_> = pages
        .get(id)
        .unwrap()
        .root
        .groups()
        .into_iter()
        .map(|(_, agent)| agent)
        .collect();
    assert_eq!(shown, ["y", "z", "fourth", "x"]);
    assert!(a.choices.get(id).is_none() && b.choices.get(id).is_none());
    assert!(!a.layouts.contains_key(id) && b.layouts.contains_key(id) && b.gap_drag.is_some());
}

#[test]
fn undo_redo_keep_current_defaults_and_do_not_revive_a_cleared_chat_detail() {
    let mut pages = Pages::initial(None);
    let page = pages.get_mut(FOCUS).unwrap();
    let first = page.root.groups()[0].0;
    page.edit_root(|root| root.set_chat_detail(4, Default::default()));
    let before = LayoutSnapshot::new(page);
    let added = page.split_pane(4, Axis::Row).unwrap();
    let mut history = LayoutHistory::default();
    history.record(before, page);
    page.edit_root(|root| {
        assert!(root.clear_chat_detail(4));
        assert!(root.set_agent(first, "current"));
        assert!(root.show_tab(4, Component::Work));
    });
    let mut choices = PageChoices::default();
    assert!(history.take(false, page, &mut choices, |_| true));
    assert_eq!(
        page.root.chat_detail(4),
        None,
        "Undo must not revive the cleared Chat detail"
    );
    assert!(page.root.find(added).is_none());
    assert_eq!(page.root.groups(), [(first, "current".into())]);
    assert_eq!(choices.shown_tab(&page.root, 4), Some(Component::Work));

    let detail = crate::chat_levels::Detail {
        level: Some(crate::chat_levels::Level::Work),
        ..Default::default()
    };
    assert!(page.edit_root(|root| root.set_chat_detail(4, detail)));
    assert!(history.take(true, page, &mut choices, |_| true));
    assert!(page.root.find(added).is_some());
    assert_eq!(page.root.chat_detail(4), Some(detail));
    assert_eq!(page.root.groups(), [(first, "current".into())]);
    assert_eq!(choices.shown_tab(&page.root, 4), Some(Component::Work));
}

#[test]
fn a_finished_drop_keeps_current_values_and_uses_fresh_ids_for_new_panes() {
    let mut pages = Pages::initial(None);
    let page = pages.get_mut(FOCUS).unwrap();
    let group = page.root.groups()[0].0;
    let old = page.split_pane(4, Axis::Row).unwrap();
    assert!(page.edit_root(|root| root.close(old)));
    let dragged = Dragged {
        pane: 4,
        tab: Some(Component::Artifacts),
        title: "Artifacts",
    };
    page.edit_root(|root| {
        root.set_agent(group, "current");
        root.show_tab(4, Component::Work);
        assert!(root.set_chat_detail(4, Default::default()));
        assert!(root.clear_chat_detail(4));
    });
    let id = page
        .drop_pane(dragged, 2, Landing::Beside(Direction::Left))
        .unwrap();
    assert_eq!(id, old + 1);
    assert_eq!(page.root.groups(), [(group, "current".into())]);
    assert_eq!(
        PageChoices::default().shown_tab(&page.root, 4),
        Some(Component::Work)
    );
    assert_eq!(page.root.chat_detail(4), None);
    assert_eq!(
        page.root.panes().iter().find(|(pane, _)| *pane == id),
        Some(&(id, Component::Artifacts))
    );
    let dragged = Dragged {
        pane: id,
        tab: None,
        title: "Artifacts",
    };
    assert_eq!(page.drop_pane(dragged, 4, Landing::Tab), Some(4));
    assert_eq!(
        PageChoices::default().shown_tab(&page.root, 4),
        Some(Component::Work)
    );
    assert_eq!(page.root.chat_detail(4), None);
    assert_eq!(page.next_node_id(), id + 1);
}

#[test]
fn a_removed_alfonso_cannot_return_from_a_closed_page_or_reset_history() {
    let mut pages = Pages::initial(None);
    let id = pages.new_page(FOCUS, "Blank").unwrap();
    let mut a = window(&id);
    a.choices.for_page(&id).picks.insert(2, "gone".into());
    assert!(matches!(
        pages.close(&id, [(A, &mut a)]),
        ClosePage::Closed(..)
    ));
    pages.retain_closed_picks(|agent| agent != "gone");
    pages.retain_closed_picks(|_| true);
    assert_eq!(pages.reopen(A, [(A, &mut a)]), Some(id.clone()));
    assert!(a.choices.get(&id).is_none());

    let page = pages.get_mut(&id).unwrap();
    let group = page.add_group(2, "default", Axis::Row).unwrap();
    a.choices.for_page(&id).picks.insert(group, "gone".into());
    assert!(pages.reset(&id, A, |_| true, &[], [(A, &mut a)]));
    a.retain_picks(|agent| agent != "gone");
    a.retain_picks(|_| true);
    let page = pages.get_mut(&id).unwrap();
    let choices = a.choices.for_page(&id);
    assert!(
        a.layouts
            .get_mut(&id)
            .unwrap()
            .take(false, page, choices, |_| true)
    );
    assert_eq!(
        choices.shown_agent(&page.root, group, |_| true),
        Some("default")
    );
}

#[test]
fn closing_a_pane_drops_the_history_steps_that_only_switched_its_tab() {
    use crate::history::PaneTab;

    let mut pages = Pages::initial(None);
    let page = pages.get_mut(FOCUS).unwrap();
    let tabbed = PaneTab::of(&page.root)
        .into_iter()
        .next()
        .expect("the Focus page has a pane holding tabs");
    let at = |shown| Place {
        tabs: vec![PaneTab {
            shown,
            ..tabbed.clone()
        }],
        ..place(FOCUS)
    };
    let mut a = window(FOCUS);
    a.history.note(place("Fleet"));
    a.history.note(at(Component::Chat));
    a.history.note(at(Component::Artifacts));
    let before = page.root.clone();
    assert!(page.edit_root(|root| root.close(tabbed.pane)));
    reconcile_page_edit(page, &before, A, [(A, &mut a)]);
    assert_eq!(
        a.history.back(place(FOCUS)),
        Some(place("Fleet")),
        "Back stopped at a tab of the closed pane"
    );
}

#[test]
fn a_saved_file_opens_identically() {
    // The saved format has not changed: a views file written now loads to
    // the same pages. A fresh file round-trips byte for
    // byte, and a legacy file with the old Transcript tab and the saved
    // Asks identity opens on the same Chat and Asks views.
    let fresh = Pages::initial(None);
    let text = fresh.to_text().unwrap();
    let reopened = Pages::initial(Some(Pages::from_text(&text).unwrap()));
    assert_eq!(fresh.views(), reopened.views());
    assert_eq!(reopened.to_text().unwrap(), text);

    let legacy = serde_json::json!({
        "pages": true,
        "views": [
            { "name": "Focus", "template": "Focus", "customized": true,
              "root": { "type": "group", "id": 12, "agent": "focus-id",
                        "root": { "type": "pane", "id": 4, "component": "transcript",
                                 "tabs": ["chat", "transcript"] } } },
            { "name": "Needs you", "customized": false,
              "root": { "type": "pane", "id": 1, "component": "needs" } },
        ],
    });
    let pages = Pages::initial(Some(Pages::from_text(&legacy.to_string()).unwrap()));
    let focus = pages.get("Focus").expect("the Focus page loads");
    assert_eq!(focus.root.panes(), [(4, Component::Chat)]);
    let needs = pages
        .get("Needs you")
        .expect("the saved Asks identity loads");
    assert_eq!(needs.title(), "Asks");
}
