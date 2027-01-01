//! The Computer permissions page in a window: where it is listed, how its
//! rows open by pointer and keyboard, what it says when its rows go, and the
//! hint that leads there. Every call is kept, never sent.

use alfonso_core::wire::permission_setup::Gone;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::holder::pane_key;
use crate::panes::settings::{nav_key, search_key, settings_pane};
use crate::screen_tests::{click, rect_of, settle};
use crate::source::permission_setup::tests::{
    answer, calls, checked, go_to, listed as unread, on_page, only, window,
};
use crate::source::permission_setup::{Answer, Call};
use crate::ui::scale::S2;

const SIZE: (f32, f32) = (1280., 800.);

fn pane(rt: &Runtime<App>) -> u64 {
    settings_pane(&rt.state, rt.state.windows.first_id()).expect("Settings is shown")
}

fn element(rt: &Runtime<App>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

fn has(rt: &Runtime<App>, words: &str) -> bool {
    count(rt, words) > 0
}

/// The key of what holds the keyboard.
fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused)
        .and_then(|element| element.key)
}

/// How many drawn words read `words`.
fn count(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|element| element.text.as_deref() == Some(words) && !element.exiting)
        .count()
}

fn hit(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 3);
}

fn push(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 3);
}

fn row_of(rt: &Runtime<App>, feature: Feature) -> rune::ElementInfo {
    let key = row_key(pane(rt), feature);
    element(rt, &key).unwrap_or_else(|| panic!("{key} is drawn"))
}

/// Which rows are open, as a screen reader hears them. A row about one
/// permission never says that it opens.
fn open_rows(rt: &Runtime<App>) -> Vec<Feature> {
    Feature::ALL
        .into_iter()
        .filter(|feature| row_of(rt, *feature).expanded == Some(true))
        .collect()
}

fn shown_page(rt: &Runtime<App>) -> Page {
    rt.state.windows.first().panes.settings.page.clone()
}

/// The page stands after Setup only while something here needs a
/// permission, and the list, Ctrl+Tab and the search all reach it.
#[test]
fn the_page_is_listed_only_while_something_needs_a_permission() {
    let mut rt = window(SIZE);
    go_to(&mut rt, Page::Setup);
    let (_, serial) = only(&mut rt);
    let entry = nav_key(pane(&rt), &Page::ComputerPermissions);
    for why in [Gone::Empty, Gone::TooOld, Gone::Unreadable] {
        rt.update(move |s, _| s.data.permission_setup.hold(Err(why), 27));
        settle(&mut rt, 2);
        assert!(rect_of(&rt, &entry).is_none(), "{why:?}");
    }
    // A press left over from before it went opens nothing.
    go_to(&mut rt, Page::ComputerPermissions);
    assert_eq!(shown_page(&rt), Page::Setup);
    answer(&mut rt, Answer::Read(serial, Ok(unread())));
    let setup = rect_of(&rt, &nav_key(pane(&rt), &Page::Setup)).unwrap();
    let listed = rect_of(&rt, &entry).expect("the page is listed");
    assert!(
        (listed[1] - (setup[1] + setup[3])).abs() <= S2 + 0.5,
        "it follows Setup: {setup:?} then {listed:?}"
    );
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    push(&mut rt, Key::Tab, ctrl);
    assert_eq!(shown_page(&rt), Page::ComputerPermissions);
    go_to(&mut rt, Page::Setup);
    hit(&mut rt, &entry);
    assert_eq!(shown_page(&rt), Page::ComputerPermissions);
    go_to(&mut rt, Page::Setup);
    let box_key = search_key(pane(&rt));
    rt.update(move |_, tx| tx.focus(box_key, true));
    settle(&mut rt, 2);
    for letter in "computer permissions".chars() {
        push(&mut rt, Key::Text(letter.to_string()), Mods::default());
    }
    push(&mut rt, Key::Enter, Mods::default());
    assert_eq!(shown_page(&rt), Page::ComputerPermissions);
}

/// A row that needs something is open once the first states are in. After
/// that only the person opens and closes it.
#[test]
fn a_row_that_needs_something_opens_once() {
    let mut rt = window(SIZE);
    rt.update(|s, _| s.data.permission_setup.hold(Ok(unread()), 27));
    go_to(&mut rt, Page::ComputerPermissions);
    let (_, serial) = only(&mut rt);
    assert!(has(&rt, rules::State::Checking.words()));
    let first = row_key(pane(&rt), Feature::ComputerUse);
    assert!(
        element(&rt, &first).is_none(),
        "a row comes with its state, or it moves once that is known"
    );
    answer(&mut rt, Answer::Read(serial, Ok(checked())));
    assert_eq!(open_rows(&rt), [Feature::ComputerUse]);
    let key = row_key(pane(&rt), Feature::ComputerUse);
    hit(&mut rt, &key);
    assert!(open_rows(&rt).is_empty());
    let check = check_key(pane(&rt));
    hit(&mut rt, &check);
    let (_, serial) = only(&mut rt);
    let button = element(&rt, &check).unwrap();
    assert!(button.disabled, "busy while it reads");
    answer(&mut rt, Answer::Read(serial, Ok(checked())));
    assert!(open_rows(&rt).is_empty(), "a later check opens none");
    // Coming back is a new visit.
    go_to(&mut rt, Page::Setup);
    calls(&mut rt);
    go_to(&mut rt, Page::ComputerPermissions);
    let (_, serial) = only(&mut rt);
    answer(&mut rt, Answer::Read(serial, Ok(checked())));
    assert_eq!(open_rows(&rt), [Feature::ComputerUse]);
}

/// Where every keyed part of the page and each word below its title stands.
/// The title's button says by itself that it checks.
fn places(rt: &Runtime<App>) -> Vec<(String, [f32; 4])> {
    let page = format!("settings-permission-{}-", pane(rt));
    let title = rect_of(rt, &check_key(pane(rt))).expect("the page’s button");
    let mut places: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|element| !element.exiting && element.rect[1] >= title[1] + title[3])
        .filter_map(|element| {
            let key = element.key.filter(|key| key.starts_with(&page));
            Some((key.or(element.text)?, element.rect))
        })
        .collect();
    places.sort_by(|a, b| a.0.cmp(&b.0));
    places
}

/// The page is whole when the person gets there, and a check that finds the
/// same again moves nothing: neither when they come back, nor on Check
/// again. Seen on a Mac whose programs CortexKit couldn’t verify, where a
/// line above the list went away during each check.
#[test]
fn a_check_that_finds_the_same_moves_nothing() {
    let unverified = || {
        let mut rows = scenes::usual("granted");
        rows.iter_mut().for_each(|row| row.2 = false);
        scenes::reading(&rows)
    };
    let mut rt = window(SIZE);
    go_to(&mut rt, Page::Setup);
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Check(serial));
    answer(&mut rt, Answer::Read(serial, Ok(unverified())));

    go_to(&mut rt, Page::ComputerPermissions);
    let first = places(&rt);
    assert!(count(&rt, rules::State::CantBeChecked.words()) > 0);
    let same = |rt: &mut Runtime<App>, first: &[(String, [f32; 4])]| {
        let (call, serial) = only(rt);
        assert_eq!(call, Call::Check(serial));
        assert_eq!(places(rt), first, "while it checks");
        answer(rt, Answer::Read(serial, Ok(unverified())));
        assert_eq!(places(rt), first, "once it has");
    };
    same(&mut rt, &first);

    go_to(&mut rt, Page::Setup);
    go_to(&mut rt, Page::ComputerPermissions);
    assert_eq!(places(&rt), first, "back on the page");
    same(&mut rt, &first);

    let check = check_key(pane(&rt));
    hit(&mut rt, &check);
    same(&mut rt, &first);
}

/// Every fact stands once: a permission alone in its row has no second name
/// or state under it, an open row leaves its state to its permissions, and
/// one line tells how a program gets into the lists.
#[test]
fn the_page_says_nothing_twice() {
    let mut rt = window(SIZE);
    on_page(&mut rt);
    for name in ["Calendar", "Reminders", "Contacts", "Mail and Messages"] {
        assert_eq!(count(&rt, name), 1, "{name}");
    }
    assert!(!has(&rt, "Calendars") && !has(&rt, "Full Disk Access"));
    assert_eq!(count(&rt, rules::State::CheckedWhenUsed.words()), 4);
    assert_eq!(count(&rt, rules::OPEN_SETTINGS), 0, "only spoken");
    assert_eq!(count(&rt, rules::TURN_ON), 2, "one for each that is off");
    let summary = "2 of 3 off";
    assert!(!has(&rt, summary));
    let key = row_key(pane(&rt), Feature::ComputerUse);
    hit(&mut rt, &key);
    assert_eq!(count(&rt, summary), 1);
    assert!(!has(&rt, rules::TURN_ON));
    assert_eq!(count(&rt, rules::SHOW_IN_FINDER), 1, "Mail's own");
}

/// The keyboard alone reaches the buttons, and a screen reader hears each
/// row's name and state.
#[test]
fn the_keyboard_opens_a_row_and_presses_its_buttons() {
    let mut rt = window(SIZE);
    on_page(&mut rt);
    let row = row_of(&rt, Feature::ComputerUse);
    assert_eq!(row.role, "button");
    assert_eq!(row.label.as_deref(), Some("Computer Use, 2 of 3 off"));
    let mail = row_of(&rt, Feature::MailAndMessages);
    assert_eq!(
        (mail.role, mail.label.as_deref(), mail.expanded),
        ("group", Some("Mail and Messages, Checked when used"), None)
    );
    let pane_id = pane(&rt);
    let tab_to = |rt: &mut Runtime<App>, key: &str| {
        rt.update(move |_, tx| tx.focus(pane_key(pane_id), true));
        settle(rt, 2);
        for _ in 0..60 {
            if focused(rt).as_deref() == Some(key) {
                return;
            }
            push(rt, Key::Tab, Mods::default());
        }
        panic!("Tab doesn't reach {key}");
    };
    let key = row_key(pane_id, Feature::ComputerUse);
    tab_to(&mut rt, &key);
    push(&mut rt, Key::Enter, Mods::default());
    assert!(open_rows(&rt).is_empty());
    push(&mut rt, Key::Enter, Mods::default());
    assert_eq!(open_rows(&rt), [Feature::ComputerUse]);
    let finder = finder_key(pane_id, Feature::ComputerUse);
    tab_to(&mut rt, &finder);
    // Calendars' list takes no file, so Finder isn't offered there.
    assert!(element(&rt, &finder_key(pane_id, Feature::Calendar)).is_none());
    let on = format!("{}-calendars-open", row_key(pane_id, Feature::Calendar));
    tab_to(&mut rt, &on);
    let button = element(&rt, &on).unwrap();
    assert_eq!(
        button.label.as_deref(),
        Some("Open System Settings, Calendars")
    );
    push(&mut rt, Key::Enter, Mods::default());
    let (call, _) = only(&mut rt);
    assert!(matches!(call, Call::Resolve(..)), "{call:?}");
    // Every button waits for that answer.
    for key in [&on, &finder] {
        assert!(element(&rt, key).unwrap().disabled, "{key}");
    }
}

#[test]
fn computer_permissions_turn_on_asks_for_the_permission_shown() {
    let mut rt = window(SIZE);
    on_page(&mut rt);
    rt.update(|s, _| {
        s.data.permission_setup.show_requests();
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    let on = format!("{}-calendars-open", row_key(pane(&rt), Feature::Calendar));
    let button = element(&rt, &on).unwrap();
    assert_eq!(button.label.as_deref(), Some("Turn on…, Calendars"));
    assert!(calls(&mut rt).is_empty());
    hit(&mut rt, &on);
    let (Call::Request(_, row), _) = only(&mut rt) else {
        panic!("the button did not ask macOS")
    };
    assert_eq!(row.feature.as_str(), "calendar");
    assert_eq!(row.permission.as_str(), "calendars");
    assert!(element(&rt, &on).unwrap().disabled);
}

/// A page that is open when its rows go stays, with one line that says why,
/// and stays listed until the window leaves it.
#[test]
fn an_open_page_says_why_its_rows_went() {
    let mut rt = window(SIZE);
    on_page(&mut rt);
    let entry = nav_key(pane(&rt), &Page::ComputerPermissions);
    let check = check_key(pane(&rt));
    for why in [Gone::Empty, Gone::TooOld, Gone::Unreadable] {
        hit(&mut rt, &check);
        let (_, serial) = only(&mut rt);
        answer(&mut rt, Answer::Read(serial, Err(why)));
        assert_eq!(shown_page(&rt), Page::ComputerPermissions);
        assert!(has(&rt, rules::gone(why)), "{why:?}");
        assert!(element(&rt, &row_key(pane(&rt), Feature::ComputerUse)).is_none());
        assert!(rect_of(&rt, &entry).is_some(), "still listed while open");
    }
    go_to(&mut rt, Page::Setup);
    assert!(rect_of(&rt, &entry).is_none());
}

/// Set up… opens the page at what the hint is about, even while that row
/// needs nothing the page can see, with the keyboard on it. The x puts the
/// hint away.
#[test]
fn a_hint_leads_to_its_row_and_can_be_closed() {
    use crate::panes::status_page::hint_keys;
    let mut rt = window(SIZE);
    rt.update(|s, _| {
        let mail = ("r2", "mail", ["full-disk-access"].as_slice());
        let calendar = ("r3", "calendar", ["calendars"].as_slice());
        crate::panes::status_page::scenes::hinted(s, &[mail, calendar]);
    });
    settle(&mut rt, 4);
    let (_, serial) = only(&mut rt);
    answer(&mut rt, Answer::Read(serial, Ok(unread())));
    // Two hints beside the one module that needs attention, in the page's
    // heading and at the bottom right alike.
    assert_eq!(count(&rt, "3 need attention"), 2);
    assert!(has(&rt, "Mail and Messages need a permission on this Mac"));
    let [_, close] = hint_keys(Feature::Calendar);
    hit(&mut rt, &close);
    assert!(!has(&rt, "Calendar needs a permission on this Mac"));
    assert_eq!(count(&rt, "2 need attention"), 2);

    let [set_up, _] = hint_keys(Feature::MailAndMessages);
    hit(&mut rt, &set_up);
    assert_eq!(shown_page(&rt), Page::ComputerPermissions);
    let key = row_key(pane(&rt), Feature::MailAndMessages);
    let (_, serial) = only(&mut rt);
    answer(&mut rt, Answer::Read(serial, Ok(checked())));
    assert_eq!(open_rows(&rt), [Feature::ComputerUse]);
    assert_eq!(focused(&rt).as_deref(), Some(key.as_str()));
}

/// The hint's notification leads to the same row.
#[test]
fn a_press_on_the_notification_opens_the_same_row() {
    let mut rt = window(SIZE);
    rt.update(|s, _| {
        let open = scenes::requests(&[("r1", "computer-use", &["accessibility"])]);
        s.data.permission_setup.hints.take(Some(&open));
        let opens = alfonso_core::notify::Opens::ComputerPermissions(Feature::ComputerUse);
        s.windows.first_mut().notice_clicks.push(opens.into());
    });
    settle(&mut rt, 4);
    assert_eq!(shown_page(&rt), Page::ComputerPermissions);
    // The rows aren't read yet, so the page says so.
    assert!(has(&rt, rules::State::Checking.words()));
    // The hint had the list read; the page's own check follows it.
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::List(serial));
    answer(&mut rt, Answer::Read(serial, Ok(unread())));
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Check(serial));
    answer(&mut rt, Answer::Read(serial, Ok(checked())));
    assert_eq!(open_rows(&rt), [Feature::ComputerUse]);
    let key = row_key(pane(&rt), Feature::ComputerUse);
    assert_eq!(focused(&rt), Some(key));
}

/// The page on a Mac whose Connected Devices macOS refuses the local network
/// or not.
fn local_network(rt: &mut Runtime<App>, refused: bool) {
    rt.update(move |s, _| super::scenes::refuse_local_network(s, refused));
    settle(rt, 3);
}

fn network_row(rt: &Runtime<App>) -> Option<rune::ElementInfo> {
    element(rt, &row_key(pane(rt), Feature::LocalNetwork))
}

/// The row about the local network stands last with the Computers page's
/// sentence, and comes and goes by itself.
#[test]
fn the_local_network_has_a_row_only_while_macos_refuses_it() {
    let sentence = rules::local_network::sentence(Some("Connected Devices"));
    let mut rt = window(SIZE);
    on_page(&mut rt);
    let before = open_rows(&rt);
    local_network(&mut rt, false);
    assert!(network_row(&rt).is_none());
    local_network(&mut rt, true);
    let row = network_row(&rt).expect("the row came");
    assert_eq!(row.label.as_deref(), Some("Local network, Off"));
    assert_eq!(row.expanded, None, "there is nothing to open");
    assert_eq!(count(&rt, &sentence), 1);
    let mail = row_of(&rt, Feature::MailAndMessages);
    assert!(row.rect[1] > mail.rect[1], "it stands last");
    assert_eq!(open_rows(&rt), before, "the others stay as they were");
    local_network(&mut rt, false);
    assert!(network_row(&rt).is_none(), "it went");
}

/// Tab reaches the row's button, and Return and Space open System
/// Settings. A window that only looks opens nothing.
#[test]
fn the_local_network_rows_button_works_by_keyboard() {
    use crate::permission_card::take_opened_alone;
    use alfonso_core::permission_card::LOCAL_NETWORK;
    let mut rt = window(SIZE);
    on_page(&mut rt);
    local_network(&mut rt, true);
    take_opened_alone();
    let pane_id = pane(&rt);
    let button = local_network_key(pane_id);
    rt.update(move |_, tx| tx.focus(pane_key(pane_id), true));
    settle(&mut rt, 2);
    for _ in 0..60 {
        if focused(&rt).as_deref() == Some(button.as_str()) {
            break;
        }
        push(&mut rt, Key::Tab, Mods::default());
    }
    assert_eq!(focused(&rt), Some(button.clone()), "Tab reaches the button");
    assert_eq!(
        element(&rt, &button).unwrap().label.as_deref(),
        Some("Open System Settings, Local Network")
    );
    push(&mut rt, Key::Enter, Mods::default());
    push(&mut rt, Key::Text(" ".into()), Mods::default());
    assert_eq!(take_opened_alone(), [LOCAL_NETWORK; 2]);
    assert!(calls(&mut rt).is_empty(), "no module is asked anything");
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    settle(&mut rt, 1);
    push(&mut rt, Key::Enter, Mods::default());
    push(&mut rt, Key::Text(" ".into()), Mods::default());
    assert!(take_opened_alone().is_empty(), "a look opened something");
}

/// Where nothing else needs a permission, the row alone lists the page, and
/// the page doesn't say that nothing needs one. Without a link the row goes:
/// nothing would say that it no longer holds.
#[test]
fn the_local_network_alone_lists_the_page() {
    let mut rt = window(SIZE);
    rt.update(|s, _| s.data.permission_setup.hold(Err(Gone::Empty), 27));
    go_to(&mut rt, Page::Setup);
    let entry = nav_key(pane(&rt), &Page::ComputerPermissions);
    assert!(rect_of(&rt, &entry).is_none());
    local_network(&mut rt, true);
    rt.update(|s, _| s.data.permission_setup.hold(Err(Gone::Empty), 27));
    settle(&mut rt, 2);
    hit(&mut rt, &entry);
    assert_eq!(shown_page(&rt), Page::ComputerPermissions);
    assert!(network_row(&rt).is_some());
    assert!(!has(&rt, rules::gone(Gone::Empty)));
    for (why, stays) in [(Gone::TooOld, true), (Gone::NoLink, false)] {
        rt.update(move |s, _| s.data.permission_setup.hold(Err(why), 27));
        settle(&mut rt, 2);
        assert!(has(&rt, rules::gone(why)), "{why:?}");
        assert_eq!(network_row(&rt).is_some(), stays, "{why:?}");
    }
}
