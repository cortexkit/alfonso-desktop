//! The page shows what it knows the moment it is opened: the list is read
//! before anybody asks for it, stays when the person goes elsewhere, and is only
//! looked at again when they come back.

use super::super::super::{TITLE, sync_setting};
use super::*;

const COPIED: &str =
    "API keys and site logins are copied to your other computers unless you keep them only here.";

/// Sentences that say the page waits for something.
fn waiting(rt: &Runtime<App>) -> Vec<String> {
    let says = |text: &String| {
        ["Finding", "Reading", "may be copied"]
            .iter()
            .any(|words| text.contains(words))
    };
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text.map(|text| text.to_string()))
        .filter(says)
        .collect()
}

fn answer_sync(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let asked = s.panes.sign_ins.sync.asks.as_ref();
        if let Some(&asked) = asked.and_then(|asks| asks.last()) {
            sync_setting::receive(s, asked, Some(true));
        }
    });
}

fn frames(rt: &mut Runtime<App>, count: u32) {
    for _ in 0..count {
        rt.frame(1. / 60.);
    }
}

/// Asserts that the page is whole in the frame it is opened in.
fn opens_whole(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.show_view_keyed(TITLE));
    rt.frame(1. / 60.);
    assert!(has_words(rt, "desktop-key"), "the list isn't there at once");
    assert_eq!(waiting(rt), Vec::<String>::new(), "the page says it waits");
    let copied = rt
        .elements()
        .iter()
        .any(|e| e.text.as_deref().is_some_and(|text| text.contains(COPIED)));
    assert!(copied, "the page doesn't say that keys are copied");
}

#[test]
fn the_list_is_there_when_the_page_is_opened_for_the_first_time() {
    REQUESTS.with_borrow_mut(Vec::clear);
    let mut rt = window_of((1250., 960.));
    rt.update(|s, _| {
        s.show_view_keyed(crate::views::COMPUTERS_PLACE);
        stand_in(s);
        s.panes.sign_ins.secrets.selected = true;
        s.panes.sign_ins.secrets.driver.test_link = Some(1);
        s.wake_for_poll();
    });
    frames(&mut rt, 3);
    reply(&mut rt, "secret.home", HOME);
    reply(&mut rt, "secret.list", LIST);
    answer_sync(&mut rt);
    frames(&mut rt, 3);
    quiet("a page out of sight reads its list once");
    opens_whole(&mut rt);
}

#[test]
fn coming_back_shows_the_list_at_once_and_only_looks_at_it_again() {
    let mut rt = local_window();
    answer_sync(&mut rt);
    frames(&mut rt, 2);
    for _ in 0..2 {
        rt.update(|s, _| s.show_view_keyed(crate::views::COMPUTERS_PLACE));
        frames(&mut rt, 3);
        quiet("a page out of sight reads nothing");
        opens_whole(&mut rt);
        frames(&mut rt, 2);
        assert!(offered(&rt, rules::ADD).is_some(), "Add waits for a look");
        reply(&mut rt, "secret.home", HOME);
        assert_eq!(waiting(&rt), Vec::<String>::new());
        reply(&mut rt, "secret.list", LIST);
        frames(&mut rt, 2);
        answer_sync(&mut rt);
        assert!(has_words(&rt, "desktop-key"));
        assert_eq!(waiting(&rt), Vec::<String>::new());
    }
}

/// Over a new connection the rows stay in sight, but nothing can be pressed on
/// them before the list was read over it.
#[test]
fn a_new_connection_keeps_the_rows_and_holds_their_buttons() {
    let mut rt = local_window();
    rt.update(|s, _| {
        s.panes.sign_ins.secrets.driver.test_link = Some(2);
        s.wake_for_poll();
    });
    frames(&mut rt, 2);
    assert!(has_words(&rt, "desktop-key"));
    assert!(offered(&rt, rules::ADD).is_none());
    reply(&mut rt, "secret.home", HOME);
    frames(&mut rt, 1);
    assert!(offered(&rt, rules::ADD).is_none());
    reply(&mut rt, "secret.list", LIST);
    frames(&mut rt, 2);
    assert!(offered(&rt, rules::ADD).is_some());
}
