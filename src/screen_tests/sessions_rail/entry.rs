//! The ways into a quick session, driven as a person drives them: the New
//! menu's quick session line, by pointer and by keyboard, from either list;
//! the panel an area with nothing in it shows when the window's Sessions
//! list has none; and Back, the title tabs and the page history around the
//! area that stands in the page's place. Readiness comes only from this
//! computer's stand-in daemon registered as a recording; nothing reaches a
//! real link.

use alfonso_core::panes::quick_sessions::{OpenDraftId, ScopeStatus};
use alfonso_core::views::PageInfo as _;

use super::*;
use crate::rail::panel::{NEW_BUTTON, PANEL, QUICK_LINE, QUICK_WORDS};
use crate::rail::quick_area::{AREA, COLUMN, EMPTY_TITLE, FORM, NEW};
use crate::rail::sessions::EMPTY;
use crate::shown::Shown;
use crate::source::quick_sessions::area::{Area, Showing, showing};
use crate::source::quick_sessions::tests::{HERE, key};
use crate::state::{FIRST, InWindow, WindowId};

/// The title bar's Back arrow.
const GO_BACK: &str = "go-back";

/// A window on the design sample, connected to this computer's stand-in
/// daemon with the sample's Fonsos as its live fleet, so the page is drawn
/// rather than the notice that the app has no link.
fn connected(size: (f32, f32)) -> Rig {
    let mut rig = Rig::with_service_sized(size);
    // The connection made the rig's model again, with no Fonso in it.
    let sample = crate::screen_tests::window_of((400., 400.))
        .state
        .model
        .agents
        .clone();
    rig.rt.update(move |s, _| {
        s.model.agents = sample;
        crate::screen_tests::paired_reads::live_sample_fleet(s);
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 4,
            ready: 4,
        };
    });
    settle(&mut rig.rt, 2);
    rig
}

/// [`connected`], offering Sessions and showing them, read in full over
/// this computer's stand-in daemon with no session, and that daemon ready
/// for quick sessions.
fn ready(size: (f32, f32)) -> Rig {
    let mut rig = connected(size);
    offer(&mut rig);
    press_switch(&mut rig, SESSIONS);
    rig.until("no sessions", |rig| {
        notice(&rig.rt).as_deref() == Some(EMPTY)
    });
    rig.ready_here();
    rig.until("the list notes a ready computer", |rig| {
        rig.rail(1).is_some_and(|rail| rail.ready)
    });
    rig
}

/// The words of the open menu's lines, top to bottom.
fn menu_lines(rt: &Runtime<App>) -> Vec<String> {
    let mut lines: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("rail-menu-"))
        })
        .collect();
    lines.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    lines.into_iter().filter_map(|e| e.label).collect()
}

/// The page window 1 shows, and its history as it stands.
fn page_and_history(rig: &Rig) -> (String, String) {
    let pages = Shown::peek(&rig.rt.state.windows.first().pages);
    (pages.shown.clone(), format!("{:?}", pages.history))
}

/// What window 1's area shows, if it stands.
fn shown(rig: &Rig) -> Option<Showing> {
    showing(&rig.rt.state, FIRST)
}

/// The form window 1's area shows.
fn form_of(rig: &Rig) -> OpenDraftId {
    match shown(rig) {
        Some(Showing::Form(id)) => id,
        other => panic!("a form, not {other:?}"),
    }
}

/// Opens an area with nothing in it over window 1's page, as no press can
/// yet: the state the panel saying there are no sessions belongs to.
fn stand_empty(rig: &mut Rig) {
    rig.rt.update(|s, _| {
        let page = Shown::peek(&s.windows.first().pages).shown.clone();
        s.windows.first_mut().quick_sessions.area = Some(Area::over(&page));
    });
    settle(&mut rig.rt, 2);
}

/// Whether the panel saying there are no quick sessions is drawn.
fn panel_drawn(rig: &Rig) -> bool {
    element(&rig.rt, COLUMN).is_some()
}

/// A key with modifiers, and the frames after it.
fn press_mods(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 4);
}

/// The window's history key for Back on this system.
pub(super) fn history_back(rt: &mut Runtime<App>) {
    if cfg!(target_os = "macos") {
        press_mods(
            rt,
            Key::Command('['),
            Mods {
                cmd: true,
                logo: true,
                ..Mods::default()
            },
        );
    } else {
        press_mods(
            rt,
            Key::Left,
            Mods {
                alt: true,
                ..Mods::default()
            },
        );
    }
}

/// Whether the title tab of page `id` is drawn as the chosen one.
fn tab_chosen(rt: &Runtime<App>, id: &str) -> bool {
    let tab = element(rt, &format!("view-{id}")).expect("the page's title tab");
    tab.fill == rt.state.palette.sheet
}

#[test]
fn the_new_menu_offers_a_quick_session_only_where_a_computer_is_ready() {
    let plain = ["Fonso\u{2026}", "Project\u{2026}", "Workspace\u{2026}"];
    // A window that doesn't offer Sessions, as in an ordinary build.
    let mut rig = connected((1280., 800.));
    click_key(&mut rig.rt, NEW_BUTTON);
    assert_eq!(menu_lines(&rig.rt), plain, "an ordinary window");
    press(&mut rig.rt, Key::Escape);

    // Offered, read over a real link that isn't registered: no entry.
    offer(&mut rig);
    press_switch(&mut rig, SESSIONS);
    rig.until("no sessions", |rig| {
        notice(&rig.rt).as_deref() == Some(EMPTY)
    });
    click_key(&mut rig.rt, NEW_BUTTON);
    assert_eq!(menu_lines(&rig.rt), plain, "offered over a real link");
    press(&mut rig.rt, Key::Escape);

    // Ready over the recording: the entry follows Fonso.
    rig.ready_here();
    for list in [SESSIONS, FONSOS] {
        press_switch(&mut rig, list);
        click_key(&mut rig.rt, NEW_BUTTON);
        assert_eq!(
            menu_lines(&rig.rt),
            [plain[0], QUICK_WORDS, plain[1], plain[2]],
            "{list}"
        );
        assert_eq!(alfonsos_words(&rig), Vec::<String>::new(), "{list}");
        press(&mut rig.rt, Key::Escape);
        assert!(element(&rig.rt, PANEL).is_none());
    }
}

#[test]
fn the_quick_session_line_opens_a_fresh_form_by_pointer_and_keyboard_from_either_list() {
    for list in [SESSIONS, FONSOS] {
        for by_key in [false, true] {
            let case = format!("{list}, by key {by_key}");
            let mut rig = ready((1280., 800.));
            press_switch(&mut rig, list);
            let before = page_and_history(&rig);
            if by_key {
                focus(&mut rig.rt, NEW_BUTTON);
                press(&mut rig.rt, Key::Text(" ".into()));
                assert_eq!(focused(&rig.rt).as_deref(), Some("rail-menu-0"), "{case}");
                press(&mut rig.rt, Key::Down);
                assert_eq!(focused(&rig.rt).as_deref(), Some(QUICK_LINE), "{case}");
                press(&mut rig.rt, Key::Enter);
            } else {
                click_key(&mut rig.rt, NEW_BUTTON);
                click_key(&mut rig.rt, QUICK_LINE);
            }
            let id = form_of(&rig);
            assert!(element(&rig.rt, PANEL).is_none(), "{case}: the menu closed");
            assert!(
                element(&rig.rt, FORM).is_some(),
                "{case}: the form is drawn"
            );
            assert!(!has_panes(&rig), "{case}: in the page's place");
            let draft = rig.host().engine().open_draft(id).expect("a real draft");
            assert_eq!(draft.owner(), &key(HERE), "{case}: on this computer");
            assert_eq!(draft.text(), "", "{case}");
            assert_eq!(page_and_history(&rig), before, "{case}: the page is kept");
            assert_eq!(
                rig.rt.state.windows.first().quick_sessions.sessions,
                list == SESSIONS,
                "{case}: the list stays"
            );

            // A second New is a fresh draft, with the first behind Back.
            click_key(&mut rig.rt, NEW_BUTTON);
            click_key(&mut rig.rt, QUICK_LINE);
            let second = form_of(&rig);
            assert_ne!(second, id, "{case}");
            assert!(rig.host().engine().open_draft(second).is_some(), "{case}");
            press(&mut rig.rt, Key::Escape);
            assert_eq!(form_of(&rig), id, "{case}: Back to the first form");
        }
    }
}

#[test]
fn the_empty_panel_shows_only_in_an_empty_area_over_a_confirmed_empty_list() {
    let mut rig = connected((1280., 800.));
    offer(&mut rig);
    press_switch(&mut rig, SESSIONS);
    rig.until("no sessions", |rig| {
        notice(&rig.rt).as_deref() == Some(EMPTY)
    });
    let before = page_and_history(&rig);
    // An empty list never replaces the page.
    assert!(has_panes(&rig));
    assert!(
        has_panes(&rig),
        "the page's panes, not a notice in their place"
    );
    assert!(element(&rig.rt, AREA).is_none());

    // An area with nothing in it, but no computer ready: no offer.
    stand_empty(&mut rig);
    assert!(element(&rig.rt, AREA).is_some());
    assert!(!panel_drawn(&rig), "not ready");

    rig.ready_here();
    rig.until("the panel", panel_drawn);
    assert_eq!(
        element(&rig.rt, NEW).and_then(|e| e.label).as_deref(),
        Some(crate::rail::quick_area::NEW_WORDS)
    );
    // Its words are drawn whole, not cut short.
    let words = rig
        .rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(crate::rail::quick_area::NEW_WORDS))
        .expect("the button's words");
    let needed = rune::text::measure(
        crate::rail::quick_area::NEW_WORDS,
        &[],
        crate::ui::scale::ACTION_LABEL,
        None,
    )
    .0;
    assert!(
        words.rect[2] + 0.5 >= needed,
        "{} for {needed}",
        words.rect[2]
    );
    assert!(top_text(&rig, EMPTY_TITLE));
    // The list label is Fonsos, and so is every word for one here.
    assert!(top_text(
        &rig,
        "Choose an approved project folder and send a message to start a chat without hiring a Fonso."
    ));
    assert_eq!(alfonsos_words(&rig), Vec::<String>::new());
    let hints = crate::rail::quick_area::hints(&InWindow::new(
        &rig.rt.state,
        rig.rt.state.windows.first_id(),
    ));
    assert_eq!(
        hints,
        Some(vec![
            ("Tab".to_owned(), "Next control"),
            ("Return".to_owned(), "New session")
        ])
    );

    // The Fonsos list isn't the Sessions list: the area stays, empty.
    press_switch(&mut rig, FONSOS);
    assert_eq!(shown(&rig), Some(Showing::Nothing));
    assert!(!panel_drawn(&rig));
    press_switch(&mut rig, SESSIONS);
    // The list is read again as it comes back into sight.
    rig.until("the panel again", panel_drawn);

    // Return with nothing focused starts a new session.
    rig.rt.update(|_, tx| tx.blur());
    settle(&mut rig.rt, 2);
    press(&mut rig.rt, Key::Enter);
    form_of(&rig);
    assert!(!panel_drawn(&rig));
    assert_eq!(page_and_history(&rig), before);
}

/// The words and spoken labels drawn in the window that say "Alfonsos".
fn alfonsos_words(rig: &Rig) -> Vec<String> {
    rig.rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .flat_map(|e| [e.text, e.label])
        .flatten()
        .filter(|words| words.contains("Alfonsos") || words.contains("an Alfonso"))
        .collect()
}

/// Whether some element draws exactly `words`.
fn top_text(rig: &Rig, words: &str) -> bool {
    rig.rt
        .elements()
        .into_iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// Whether the page's panes are drawn in the main area.
fn has_panes(rig: &Rig) -> bool {
    rig.rt.elements().into_iter().any(|e| {
        !e.exiting
            && e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("pane-inset-"))
    })
}

#[test]
fn a_list_loading_out_of_reach_or_missing_a_computer_never_shows_the_empty_panel() {
    let mut rig = ready((1280., 800.));
    stand_empty(&mut rig);
    assert!(panel_drawn(&rig), "this computer alone, read in full");

    // A, paired with its watch silent, has had no first read.
    let a = Recorder::new();
    a.script.hold_silent(true);
    rig.link("fa", Some(&a));
    rig.inventory(&[("fa", Some(A))]);
    rig.until("A listed", |rig| {
        rig.rail(1)
            .is_some_and(|rail| rail.owners.contains_key(&key(A)))
    });
    rig.settle();
    assert!(!panel_drawn(&rig), "loading");
    assert_ne!(notice(&rig.rt).as_deref(), Some(EMPTY));

    a.notice(&crate::source::quick_sessions::recorders::opening_notice());
    rig.until("A read", |rig| {
        rig.status(1, A) == Some(ScopeStatus::Complete)
    });
    rig.until("the panel", panel_drawn);

    // Out of reach after a read: its last read is out of date.
    rig.link("fa", None);
    rig.until("A out of date", |rig| {
        rig.status(1, A) == Some(ScopeStatus::Stale)
    });
    rig.settle();
    assert!(!panel_drawn(&rig), "out of reach");

    // A second pairing claims A, so A's link no longer proves it.
    let mut rig = ready((1280., 800.));
    stand_empty(&mut rig);
    rig.pair("fa", A);
    rig.until("A read", |rig| {
        rig.status(1, A) == Some(ScopeStatus::Complete)
    });
    rig.until("the panel", panel_drawn);
    rig.inventory(&[("fa", Some(A)), ("fz", Some(A))]);
    rig.until("A unproven", |rig| {
        rig.record(A).last() == Some(&crate::source::quick_sessions::Standing::Unavailable)
    });
    rig.settle();
    assert!(!panel_drawn(&rig), "a computer the list can't prove");
}

#[test]
fn switching_lists_keeps_the_page_the_area_and_its_form() {
    let mut rig = ready((1280., 800.));
    let before = page_and_history(&rig);
    for list in [FONSOS, SESSIONS] {
        press_switch(&mut rig, list);
        assert!(
            element(&rig.rt, AREA).is_none(),
            "{list}: no area of its own"
        );
        assert_eq!(page_and_history(&rig), before, "{list}");
    }
    click_key(&mut rig.rt, NEW_BUTTON);
    click_key(&mut rig.rt, QUICK_LINE);
    let id = form_of(&rig);
    for list in [FONSOS, SESSIONS, FONSOS] {
        press_switch(&mut rig, list);
        assert_eq!(shown(&rig), Some(Showing::Form(id)), "{list}");
        assert!(element(&rig.rt, FORM).is_some(), "{list}");
        assert_eq!(page_and_history(&rig), before, "{list}");
    }
}

#[test]
fn back_by_escape_the_title_arrow_and_the_history_key_steps_out_to_the_same_page() {
    let mut rig = ready((1280., 800.));
    let before = page_and_history(&rig);
    let page = before.0.clone();
    let arrow = |rig: &Rig| element(&rig.rt, GO_BACK).expect("the Back arrow").focusable;
    let arrow_before = arrow(&rig);
    assert!(tab_chosen(&rig.rt, &page));

    click_key(&mut rig.rt, NEW_BUTTON);
    click_key(&mut rig.rt, QUICK_LINE);
    let first = form_of(&rig);
    assert!(
        !tab_chosen(&rig.rt, &page),
        "no tab is chosen while the area stands"
    );
    assert!(arrow(&rig), "Back leaves the area");
    click_key(&mut rig.rt, NEW_BUTTON);
    click_key(&mut rig.rt, QUICK_LINE);
    let second = form_of(&rig);
    click_key(&mut rig.rt, NEW_BUTTON);
    click_key(&mut rig.rt, QUICK_LINE);
    assert_eq!(
        Shown::peek(&rig.rt.state.windows.first().quick_sessions)
            .area
            .as_ref()
            .map(Area::steps),
        Some(2)
    );

    // Escape, the history key, then the title arrow.
    press(&mut rig.rt, Key::Escape);
    assert_eq!(form_of(&rig), second, "Escape");
    history_back(&mut rig.rt);
    assert_eq!(form_of(&rig), first, "the history key");
    rig.rt.update(|s, _| {
        use crate::source::quick_sessions::forms;
        forms::words_mut(s, first).unwrap().insert("Hello");
        forms::edited(s, first);
    });
    click_key(&mut rig.rt, GO_BACK);
    assert_eq!(shown(&rig), None);
    assert!(has_panes(&rig), "the page again");
    assert!(tab_chosen(&rig.rt, &page));
    assert_eq!(page_and_history(&rig), before, "no step was taken");
    assert_eq!(arrow(&rig), arrow_before);
    // Leaving the area keeps the forms with words that the window opened.
    assert!(rig.host().engine().open_draft(first).is_some());
    assert!(rig.host().engine().open_draft(second).is_none());
}

/// A quick session stands in front of the place the window showed: the rail
/// marks none then, and the window goes by the session.
#[test]
fn a_quick_session_over_a_place_marks_no_place_and_names_the_window() {
    let mut rig = ready((1280., 800.));
    let marked = |rig: &Rig| {
        let place = element(&rig.rt, "place-Rooms").expect("Rooms on the rail");
        place.fill == rig.rt.state.palette.sheet
    };
    let title = |rig: &Rig| {
        Shown::peek(&rig.rt.state.window_place)
            .title(1)
            .map(str::to_owned)
    };
    click_key(&mut rig.rt, "place-Rooms");
    rig.until("Rooms marked", |rig| marked(rig));
    assert_eq!(title(&rig).as_deref(), Some("Alfonso \u{2014} Rooms"));
    click_key(&mut rig.rt, NEW_BUTTON);
    click_key(&mut rig.rt, QUICK_LINE);
    rig.settle();
    form_of(&rig);
    assert!(!marked(&rig));
    assert_eq!(
        title(&rig).as_deref(),
        Some("Alfonso \u{2014} New quick session")
    );
    // A press on the place leaves the session for it.
    click_key(&mut rig.rt, "place-Rooms");
    rig.settle();
    assert_eq!(shown(&rig), None);
    rig.until("Rooms marked again", |rig| marked(rig));
    assert_eq!(title(&rig).as_deref(), Some("Alfonso \u{2014} Rooms"));
}

#[test]
fn a_title_tab_press_leaves_the_area_even_for_the_page_under_it() {
    let mut rig = ready((1280., 800.));
    let before = page_and_history(&rig);
    let page = before.0.clone();
    click_key(&mut rig.rt, NEW_BUTTON);
    click_key(&mut rig.rt, QUICK_LINE);
    form_of(&rig);
    click_key(&mut rig.rt, &format!("view-{page}"));
    assert_eq!(shown(&rig), None);
    assert!(has_panes(&rig));
    assert!(tab_chosen(&rig.rt, &page));
    assert_eq!(page_and_history(&rig).0, page);

    // Another page's tab shows that page, and the area is gone with it.
    click_key(&mut rig.rt, NEW_BUTTON);
    click_key(&mut rig.rt, QUICK_LINE);
    form_of(&rig);
    let other = rig
        .rt
        .state
        .views()
        .iter()
        .find(|view| view.id != page && view.is_page())
        .expect("a second page")
        .id
        .clone();
    click_key(&mut rig.rt, &format!("view-{other}"));
    assert_eq!(shown(&rig), None);
    assert!(tab_chosen(&rig.rt, &other));
    click_key(&mut rig.rt, &format!("view-{page}"));
    assert_eq!(shown(&rig), None, "coming back doesn't bring the area back");
}

#[test]
fn each_window_has_its_own_area_and_two_windows_share_one_watch_per_computer() {
    let mut rig = ready((1280., 800.));
    let a = rig.pair("fa", A);
    rig.until("A read", |rig| {
        rig.status(1, A) == Some(ScopeStatus::Complete)
    });
    rig.rt.update(|s, _| {
        s.open_test_window("w2");
        let id = s.windows.id(Some("w2")).unwrap();
        let window = s.windows.get_mut(id);
        window.on_screen = true;
        *window.quick_sessions = WindowChoice::offered();
        window.quick_sessions.sessions = true;
    });
    rig.until("w2 read", |rig| {
        rig.status(2, HERE) == Some(ScopeStatus::Complete)
            && rig.status(2, A) == Some(ScopeStatus::Complete)
    });
    rig.settle();
    assert_eq!(
        rig.service().script.watches(),
        1,
        "one watch of this computer"
    );
    assert_eq!((a.script.watches(), a.open_watches()), (1, 1), "one of A");

    let w2: WindowId = rig.rt.state.windows.id(Some("w2")).unwrap();
    let first_page = page_and_history(&rig);
    let mut opened = None;
    rig.rt.update(|s, _| {
        opened = crate::source::quick_sessions::area::open_new(s, w2);
    });
    let opened = opened.expect("w2 opens a form");
    settle(&mut rig.rt, 2);
    assert_eq!(
        showing(&rig.rt.state, w2),
        Some(Showing::Form(opened)),
        "w2's form"
    );
    assert_eq!(shown(&rig), None, "window 1 has no area");
    assert!(has_panes(&rig), "window 1 shows its page");
    assert_eq!(page_and_history(&rig), first_page);
    assert_eq!(rig.service().script.watches(), 1);
    assert_eq!(a.script.watches(), 1);

    // A form with words that a window opened closes with it, and only then.
    rig.rt.update(|s, _| {
        use crate::source::quick_sessions::{area, forms};
        forms::words_mut(s, opened).unwrap().insert("Hello");
        forms::edited(s, opened);
        area::leave(s, w2);
    });
    assert!(rig.host().engine().open_draft(opened).is_some());
    rig.rt
        .update(|s, _| crate::placement::forget_window(s, Some("w2")));
    rig.settle();
    assert!(rig.host().engine().open_draft(opened).is_none());
}

#[test]
fn losing_readiness_takes_the_entry_and_the_panel_away_and_a_late_press_opens_nothing() {
    let plain = ["Fonso\u{2026}", "Project\u{2026}", "Workspace\u{2026}"];
    let mut rig = connected((1280., 800.));
    offer(&mut rig);
    press_switch(&mut rig, SESSIONS);
    let a = rig.pair("fa", A);
    rig.until("this computer and A read", |rig| {
        rig.status(1, HERE) == Some(ScopeStatus::Complete)
            && rig.status(1, A) == Some(ScopeStatus::Complete)
    });
    rig.ready_paired(A, &a);
    stand_empty(&mut rig);
    rig.until("the panel", panel_drawn);
    click_key(&mut rig.rt, NEW_BUTTON);
    assert_eq!(
        menu_lines(&rig.rt),
        [plain[0], QUICK_WORDS, plain[1], plain[2]]
    );
    press(&mut rig.rt, Key::Escape);

    // A's link is replaced: what was registered no longer stands for it.
    let outsider = Recorder::new();
    rig.link("fa", Some(&outsider));
    rig.until("no computer ready", |rig| {
        rig.rail(1).is_some_and(|rail| !rail.ready)
    });
    rig.settle();
    assert!(!panel_drawn(&rig));
    assert_eq!(shown(&rig), Some(Showing::Nothing), "the area stays");
    click_key(&mut rig.rt, NEW_BUTTON);
    assert_eq!(menu_lines(&rig.rt), plain);
    press(&mut rig.rt, Key::Escape);

    // Neither Return nor a press drawn before the loss opens a form.
    rig.rt.update(|_, tx| tx.blur());
    settle(&mut rig.rt, 2);
    press(&mut rig.rt, Key::Enter);
    rig.rt.update(crate::rail::quick_area::start);
    rig.settle();
    assert_eq!(shown(&rig), Some(Showing::Nothing));
    assert!(
        rig.host()
            .engine()
            .open_draft(OpenDraftId::new(1))
            .is_none(),
        "no draft was made"
    );
}

/// The New menu's line keyed `key`, as drawn now.
fn menu_line(rig: &Rig, key: &str) -> Option<ElementInfo> {
    element(&rig.rt, key)
}

/// Whether the point `(x, y)` lies in `rect`.
fn holds(rect: [f32; 4], (x, y): (f32, f32)) -> bool {
    let [left, top, w, h] = rect;
    x >= left && x < left + w && y >= top && y < top + h
}

/// The point `share` of the way down line `key`, across its middle.
fn point_in(rig: &Rig, key: &str, share: f32) -> (f32, f32) {
    let [x, y, w, h] = menu_line(rig, key)
        .unwrap_or_else(|| panic!("{key} is drawn"))
        .rect;
    (x + w / 2., y + h * share)
}

/// What a release in the open New menu may have done: nothing, when the
/// menu is still open with no dialog over it, no form opened and the page
/// as it was.
fn nothing_chosen(rig: &Rig, before: &(String, String), case: &str) {
    let window = rig.rt.state.windows.first();
    assert!(
        window.rail_panel.new_open(),
        "{case}: the release chose a different menu entry (form {:?}, dialog {}, view {})",
        shown(rig),
        window.dialog.is_some(),
        rig.rt.state.view_of(FIRST).title(),
    );
    assert!(window.dialog.is_none(), "{case}: no dialog");
    assert_eq!(shown(rig), None, "{case}: no form");
    assert!(
        rig.host()
            .engine()
            .open_draft(OpenDraftId::new(1))
            .is_none(),
        "{case}: no draft"
    );
    assert_eq!(&page_and_history(rig), before, "{case}: the page");
}

/// Window 1 offering and showing Sessions, with this computer and paired A
/// read in full, A's recording link bound but not yet registered as ready.
fn bound_a() -> (Rig, Arc<Recorder>) {
    let mut rig = connected((1280., 800.));
    offer(&mut rig);
    press_switch(&mut rig, SESSIONS);
    let a = rig.pair("fa", A);
    rig.until("this computer and A read", |rig| {
        rig.status(1, HERE) == Some(ScopeStatus::Complete)
            && rig.status(1, A) == Some(ScopeStatus::Complete)
    });
    (rig, a)
}

#[test]
fn a_press_held_on_quick_session_never_lands_on_project_when_readiness_goes() {
    let (mut rig, a) = bound_a();
    rig.ready_paired(A, &a);
    let before = page_and_history(&rig);
    click_key(&mut rig.rt, NEW_BUTTON);
    let held = point_in(&rig, QUICK_LINE, 0.8);
    rig.rt.pointer_move(held.0, held.1);
    rig.rt.pointer_down(held.0, held.1);
    rig.rt.frame(0.);

    // A new link for A takes readiness away while the press is held.
    let outsider = Recorder::new();
    rig.link("fa", Some(&outsider));
    rig.until("Quick session gone", |rig| {
        menu_line(rig, QUICK_LINE).is_none()
    });
    let project = menu_line(&rig, "rail-menu-1").expect("Project…");
    assert_eq!(project.label.as_deref(), Some("Project\u{2026}"));
    assert!(
        holds(project.rect, held),
        "Project… now lies under the press"
    );

    rig.rt.pointer_up(held.0, held.1);
    rig.rt.frame(0.);
    nothing_chosen(&rig, &before, "released over Project…");

    // A fresh press on Project… is Project's.
    rig.rt.frame(1.);
    click_key(&mut rig.rt, "rail-menu-1");
    let window = rig.rt.state.windows.first();
    assert!(!window.rail_panel.is_open(), "Project… closed the menu");
    assert!(
        window.dialog.is_some()
            || rig.rt.state.view_of(FIRST).title() == alfonso_core::panes::projects::TITLE,
        "Project… asked which workspace or showed Projects"
    );
    assert_eq!(shown(&rig), None);
}

#[test]
fn a_press_held_on_project_never_lands_on_quick_session_when_readiness_comes() {
    let (mut rig, a) = bound_a();
    let before = page_and_history(&rig);
    click_key(&mut rig.rt, NEW_BUTTON);
    assert!(menu_line(&rig, QUICK_LINE).is_none(), "not ready yet");
    // Low on Project…, where Quick session will stand once it comes.
    let held = point_in(&rig, "rail-menu-1", 0.2);
    rig.rt.pointer_move(held.0, held.1);
    rig.rt.pointer_down(held.0, held.1);
    rig.rt.frame(0.);

    rig.ready_paired(A, &a);
    rig.until("Quick session shown", |rig| {
        menu_line(rig, QUICK_LINE).is_some()
    });
    let quick = menu_line(&rig, QUICK_LINE).expect("Quick session…");
    assert!(
        holds(quick.rect, held),
        "Quick session… now lies under the press"
    );
    assert!(
        rig.rt.state.windows.first().rail_panel.new_open(),
        "open while held"
    );

    rig.rt.pointer_up(held.0, held.1);
    rig.rt.frame(0.);
    nothing_chosen(&rig, &before, "released over Quick session…");

    // A fresh press on Quick session… opens a form.
    rig.rt.frame(1.);
    click_key(&mut rig.rt, QUICK_LINE);
    assert!(!rig.rt.state.windows.first().rail_panel.is_open());
    form_of(&rig);
}

#[test]
fn the_arrows_step_through_the_new_menus_lines_as_drawn_now() {
    let (mut rig, a) = bound_a();
    rig.ready_paired(A, &a);
    focus(&mut rig.rt, NEW_BUTTON);
    press(&mut rig.rt, Key::Text(" ".into()));
    assert_eq!(focused(&rig.rt).as_deref(), Some("rail-menu-0"));
    for (key, to) in [
        (Key::Down, QUICK_LINE),
        (Key::Down, "rail-menu-1"),
        (Key::Down, "rail-menu-2"),
        (Key::Down, "rail-menu-0"),
        (Key::Up, "rail-menu-2"),
        (Key::Up, "rail-menu-1"),
        (Key::Up, QUICK_LINE),
        (Key::Home, "rail-menu-0"),
        (Key::End, "rail-menu-2"),
    ] {
        press(&mut rig.rt, key.clone());
        assert_eq!(focused(&rig.rt).as_deref(), Some(to), "{key:?}");
    }

    // With readiness gone, the arrows skip the line that went.
    let outsider = Recorder::new();
    rig.link("fa", Some(&outsider));
    rig.until("Quick session gone", |rig| {
        menu_line(rig, QUICK_LINE).is_none()
    });
    press(&mut rig.rt, Key::Home);
    for (key, to) in [
        (Key::Down, "rail-menu-1"),
        (Key::Up, "rail-menu-0"),
        (Key::Up, "rail-menu-2"),
    ] {
        press(&mut rig.rt, key.clone());
        assert_eq!(focused(&rig.rt).as_deref(), Some(to), "{key:?}");
    }
}
