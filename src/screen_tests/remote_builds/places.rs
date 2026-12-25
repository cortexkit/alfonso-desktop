//! The three places in each state of the answer, looked at the way a
//! person reaches them: the list of pages and a pointer on its rows,
//! Ctrl+Tab through the pages, Tab through the controls, typing into a
//! field, the command list and the search box.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    /// The catalog is observed and its read is in flight, unanswered.
    Loading,
    Positive,
    Negative,
    /// A dated reply that doesn't know, as one for a failed check is.
    Unknown,
}

/// The page the window draws, which is Appearance in place of a page the
/// rule withholds.
fn drawn_page(rt: &Runtime<App>) -> Page {
    crate::panes::settings::shown_page(&rt.state, FIRST).clone()
}

/// How many matches of the window's search start with `title`.
fn found(rt: &Runtime<App>, title: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.role == "link")
        .filter(|e| {
            e.label
                .as_deref()
                .is_some_and(|label| label == title || label.starts_with(&format!("{title}, ")))
        })
        .count()
}

/// The list of pages and AFT's page, which the window shows.
#[track_caller]
fn assert_shown(rt: &Runtime<App>, shown: bool, case: &str) {
    assert_eq!(in_list(rt, MOTOR), shown, "{case}: Remote Builds listed");
    assert_eq!(in_list(rt, PREFRONTAL), shown, "{case}: Prefrontal listed");
    assert!(in_list(rt, TWIN), "{case}: the module with the same title");
    assert!(in_list(rt, AFT), "{case}: AFT, which has more to show");
    assert_eq!(drawn_page(rt), Page::Module(AFT.into()), "{case}");
    assert_eq!(
        shows(rt, "Remote runs"),
        shown,
        "{case}: the group's heading"
    );
    for (path, words) in GROUP {
        assert_eq!(shows(rt, words), shown, "{case}: {path}");
    }
    for path in [ENABLED, LIMIT, MODE] {
        assert_eq!(control(rt, path), shown, "{case}: {path}'s control");
    }
    for (path, words) in KEPT {
        assert!(shows(rt, words), "{case}: {path}");
    }
    assert!(control(rt, EXTRA) && control(rt, LOCAL), "{case}");
}

/// Every way to the three places from AFT's page, which the window shows
/// again afterwards: a pointer on the list, Ctrl+Tab, Tab, and the
/// command list.
#[track_caller]
fn assert_reached(rt: &mut Runtime<App>, shown: bool, case: &str) {
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    // A pointer on the list: the module with the same title always opens,
    // and the hidden pages have no row to press.
    click_nav(rt, TWIN);
    wait_for(rt, |rt| control(rt, POOL));
    assert!(shows(rt, TWIN_SWITCH), "{case}: the twin keeps its group");
    if shown {
        click_nav(rt, MOTOR);
        wait_for(rt, |rt| drawn_page(rt) == Page::Module(MOTOR.into()));
        assert!(control(rt, POOL), "{case}");
        click_nav(rt, PREFRONTAL);
        wait_for(rt, |rt| control(rt, LIMIT));
        assert!(shows(rt, "Allow remote runs"), "{case}");
    }
    click_nav(rt, AFT);
    wait_for(rt, |rt| control(rt, LOCAL));

    // Ctrl+Tab steps over every page the list leaves out.
    let mut stepped = Vec::new();
    for _ in 0..12 {
        press(rt, Key::Tab, ctrl);
        stepped.push(own_page(rt));
    }
    let module = |id: &str| Page::Module(id.into());
    assert!(stepped.contains(&module(TWIN)) && stepped.contains(&module(AFT)));
    assert_eq!(
        stepped.contains(&module(MOTOR)),
        shown,
        "{case}: {stepped:?}"
    );
    assert_eq!(stepped.contains(&module(PREFRONTAL)), shown, "{case}");
    click_nav(rt, AFT);
    wait_for(rt, |rt| control(rt, LOCAL));

    // Tab reaches every control the page draws, and none it leaves out.
    let mut stops: Vec<String> = Vec::new();
    for _ in 0..160 {
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        rt.frame(0.);
        let Some(at) = focused(rt) else { continue };
        if stops.first() == Some(&at) {
            break;
        }
        if !stops.contains(&at) {
            stops.push(at);
        }
    }
    let pane = pane(rt);
    let hidden = format!("settings-value-{pane}-/remote_exec/");
    assert!(
        stops.contains(&control_key(pane, LOCAL)),
        "{case}: {stops:?}"
    );
    assert!(
        stops.contains(&control_key(pane, EXTRA)),
        "{case}: {stops:?}"
    );
    assert_eq!(
        stops.iter().any(|stop| stop.starts_with(&hidden)),
        shown,
        "{case}: {stops:?}"
    );

    // The command list offers the withheld pages only with the answer.
    command_list(rt, "Settings");
    let rows = command_rows(rt);
    let count = |module: &str| {
        let label = command_label(rt, module);
        rows.iter().filter(|row| **row == label).count()
    };
    let same = usize::from(command_label(rt, MOTOR) == command_label(rt, TWIN));
    assert_eq!(count(MOTOR), usize::from(shown) + same, "{case}: {rows:?}");
    assert_eq!(count(PREFRONTAL), usize::from(shown), "{case}: {rows:?}");
    assert_eq!(count(AFT), 1, "{case}: {rows:?}");
    assert!(count(TWIN) >= 1, "{case}: {rows:?}");
    close_dialog(rt);
}

/// The search box finds a setting of the three places only with the
/// answer, and always the settings beside them. It is left holding words.
#[track_caller]
fn assert_found(rt: &mut Runtime<App>, shown: bool, case: &str) {
    search(rt, "Remote runner words");
    wait_for(rt, |rt| found(rt, "Remote runner words") == 1);
    for words in ["Local remote switch", TWIN_SWITCH] {
        search(rt, words);
        wait_for(rt, |rt| found(rt, words) == 1);
    }
    // AFT's and Prefrontal's.
    search(rt, "Remote run limit");
    assert_eq!(
        found(rt, "Remote run limit"),
        2 * usize::from(shown),
        "{case}"
    );
    search(rt, "Allow remote runs");
    assert_eq!(
        found(rt, "Allow remote runs"),
        2 * usize::from(shown),
        "{case}"
    );
    // Remote Builds' and the twin's.
    search(rt, "Build pool");
    assert_eq!(found(rt, "Build pool"), 1 + usize::from(shown), "{case}");
}

/// Each answer shows the three places, or leaves them out, in the list of
/// pages, on AFT's page, by pointer, Ctrl+Tab and Tab, in the command list
/// and in the search box. Only a positive shows them. A setting typed into
/// is held in the draft and counted on the foot. Answering the read that a
/// still loading window waits for shows them.
#[test]
fn only_a_positive_answer_shows_the_three_places() {
    use Answer::*;
    for state in [Loading, Positive, Negative, Unknown] {
        let case = format!("{state:?}");
        let shown = state == Positive;
        let mut rt = fleet(Page::Module(AFT.into()));
        wait_for(&mut rt, |rt| control(rt, LOCAL));
        assert!(!reads(&mut rt), "{case}: no read before the catalog");
        let _watch = observe(&mut rt);
        match state {
            Loading => settle(&mut rt, 3),
            Positive => answer(&mut rt, positive(ACCOUNT, START)),
            Negative => answer(&mut rt, reply(Some(false), Some(ACCOUNT), START)),
            Unknown => answer(&mut rt, reply(None, Some(ACCOUNT), START)),
        }
        assert_eq!(proof(&rt).is_some(), shown, "{case}");
        assert_shown(&rt, shown, &case);
        assert_reached(&mut rt, shown, &case);

        // A setting typed into is held and counted; Review stays offered.
        let path = if shown { LIMIT } else { LOCAL };
        type_into(&mut rt, path, "7");
        assert_eq!(
            change(&rt, AFT, path),
            Some(EditAction::Set(json!(7))),
            "{case}"
        );
        assert_eq!(text_of(&rt, SUMMARY), Some(unsaved(&rt, AFT, 1)), "{case}");
        assert!(!disabled(&rt, REVIEW), "{case}");

        assert_found(&mut rt, shown, &case);
        if state == Loading {
            answer(&mut rt, positive(ACCOUNT, START));
            assert!(proof(&rt).is_some(), "the read was in flight");
            assert_eq!(
                found(&rt, "Build pool"),
                2,
                "the answer shows Remote Builds"
            );
        }
    }
}

/// Losing the answer while the group is shown, with a value typed into it
/// and the keyboard in its field, leaves the group out at once. The typed
/// value stays in the draft and on the foot's count; Review can't be
/// pressed, Discard can, and typing on reaches nothing hidden. The answer
/// given again brings the rows back with the value as typed.
#[test]
fn losing_the_answer_while_shown_withholds_the_places_and_keeps_the_typed_value() {
    let mut rt = fleet(Page::Module(AFT.into()));
    let watch = grant(&mut rt);
    wait_for(&mut rt, |rt| control(rt, LIMIT));
    let field = control_key(pane(&rt), LIMIT);
    type_over(&mut rt, &field, "7");
    let typed = Some(EditAction::Set(json!(7)));
    assert_eq!(change(&rt, AFT, LIMIT), typed);
    assert_eq!(focused(&rt), Some(field));

    rt.update(|s, _| watch.end(&mut s.data));
    wait_for(&mut rt, |rt| !control(rt, LIMIT));
    assert!(
        focused(&rt).is_none_or(|key| !key.contains("/remote_exec/")),
        "{:?}",
        focused(&rt)
    );
    push(&mut rt, Key::Text("9".into()));
    assert_eq!(
        change(&rt, AFT, LIMIT),
        typed,
        "typing reaches nothing hidden"
    );
    let held = draft(&rt, AFT).expect("the draft stays");
    assert_eq!(
        text_of(&rt, SUMMARY),
        Some(unsaved(&rt, AFT, held.held().len()))
    );
    assert!(disabled(&rt, REVIEW) && !disabled(&rt, DISCARD));
    assert_shown(&rt, false, "lost");
    assert_reached(&mut rt, false, "lost");
    assert_eq!(change(&rt, AFT, LIMIT), typed);

    rt.update(|s, _| watch.relist(&mut s.data));
    answer(&mut rt, positive(ACCOUNT, START));
    wait_for(&mut rt, |rt| control(rt, LIMIT));
    assert_eq!(change(&rt, AFT, LIMIT), typed);
    assert!(!disabled(&rt, REVIEW));
    assert_shown(&rt, true, "given again");
    assert_found(&mut rt, true, "given again");
}

/// AFT read with nothing but the group has no page without the answer, as
/// a module whose settings are empty has none: it is not listed, has no
/// command, and the window draws Appearance while keeping AFT as its page.
/// The answer brings the page back; losing it again takes it away.
#[test]
fn an_aft_schema_of_only_the_group_has_no_page_until_the_answer() {
    let mut rt = fleet(Page::Module(AFT.into()));
    rt.update(|s, _| install(s, AFT, json!({"remote_exec": remote_runs()})));
    wait_for(&mut rt, |rt| !in_list(rt, AFT));
    assert_eq!(own_page(&rt), Page::Module(AFT.into()));
    assert_eq!(drawn_page(&rt), Page::Appearance);
    assert!(in_list(&rt, TWIN));
    command_list(&mut rt, "Settings");
    let label = command_label(&rt, AFT);
    assert!(!command_rows(&rt).contains(&label));
    close_dialog(&mut rt);

    let watch = grant(&mut rt);
    wait_for(&mut rt, |rt| control(rt, LIMIT));
    assert!(in_list(&rt, AFT));
    assert_eq!(drawn_page(&rt), Page::Module(AFT.into()));
    command_list(&mut rt, "Settings");
    assert!(command_rows(&rt).contains(&label));
    close_dialog(&mut rt);

    rt.update(|s, _| watch.end(&mut s.data));
    wait_for(&mut rt, |rt| !in_list(rt, AFT));
    assert_eq!(drawn_page(&rt), Page::Appearance);
    assert_eq!(own_page(&rt), Page::Module(AFT.into()));
}

/// The group's list has a page of its own, which closes with the answer:
/// the window draws Appearance and keeps the list's page, which comes back
/// with the answer.
#[test]
fn a_page_inside_the_group_closes_with_the_answer_and_returns_with_it() {
    let mut rt = fleet(Page::Module(AFT.into()));
    let watch = grant(&mut rt);
    let workers = Page::Values(AFT.into(), WORKERS.into());
    rt.update(|s, tx| crate::panes::settings::open(s, workers.clone(), tx));
    wait_for(&mut rt, |rt| shows(rt, "Remote worker names"));
    assert_eq!(drawn_page(&rt), workers);

    rt.update(|s, _| watch.end(&mut s.data));
    wait_for(&mut rt, |rt| drawn_page(rt) == Page::Appearance);
    settle(&mut rt, 3);
    assert_eq!(own_page(&rt), workers);
    assert!(!shows(&rt, "Remote worker names"));

    rt.update(|s, _| watch.relist(&mut s.data));
    answer(&mut rt, positive(ACCOUNT, START));
    wait_for(&mut rt, |rt| drawn_page(rt) == workers);
}
