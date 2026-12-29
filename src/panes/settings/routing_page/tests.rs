//! Window tests of the page around its tabs: when it stands, where a window
//! is on it, how its draft and Settings' own keep out of each other's way,
//! and the bar. The test stands in for the connection, with the replies of
//! the draft samples and the helpers of the tests that check what is sent.

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::panes::settings::routing_page::draft::By;
use alfonso_core::wire::routing_page::Failure;
use alfonso_core::wire::settings::EditAction;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::super::toolbar::depth_key;
use super::super::{
    act_stage, go, key_for, open_at, sample as settings_sample, select_level, settings_pane,
};
use super::*;
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::source::routing_page::tests::saves::settings_read;
use crate::source::routing_page::tests::{
    self as wire, DELEGATED, PAGE, PAGE_CHANGE, ROUTING, SUMMARY, never, sample, serve,
};
use crate::state::FIRST;
use crate::views::SETTINGS_PLACE;

mod asks;
mod bar;
mod keys_withheld;
mod locks;
mod paid_choice;
mod picture_window;
pub(super) mod pictures;
mod place;
mod reach;
mod room;
mod vault_names;
mod windows;

const B: Option<&str> = Some("routing-page-b");
const STRATEGY: &str = "/accounts/strategy";

/// A window on the module's page in Settings, over a connection where
/// routing serves the page. Its first read has no answer yet.
pub(super) fn unread() -> Runtime<App> {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        s.show_view_keyed(SETTINGS_PLACE);
        serve(s);
        let own = views_mut(s, FIRST);
        own.page = Page::Module(module().into());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    rt
}

/// The same with the page and the module's own settings read.
pub(super) fn read() -> Runtime<App> {
    let mut rt = unread();
    answer(&mut rt, &sample(PAGE));
    rt.update(|s, _| settings_read(s));
    settle(&mut rt, 3);
    rt
}

/// The same after a press that leaves the sample's draft of two edits.
pub(super) fn drafted() -> Runtime<App> {
    let mut rt = read();
    press_never(&mut rt, FIRST);
    answer(&mut rt, &sample(PAGE_CHANGE));
    assert!(holds(&rt));
    rt
}

/// Opens window B, which shows what the first one shows, on `page`.
pub(super) fn open_b(rt: &mut Runtime<App>, page: Page) {
    rt.update(|s, _| s.open_test_window(B.unwrap()));
    in_window(rt, B, move |s, tx| {
        let pane = settings_pane(s, B).expect("B shows Settings");
        go(s, pane, page, tx);
        *s.windows.get_mut(B).gate = Gate::settled(crate::gate::now(s));
    });
    refresh(rt);
}

pub(super) fn routing_module() -> Page {
    Page::Module(module().into())
}

/// Does `act` for input in window `which`.
pub(super) fn in_window(
    rt: &mut Runtime<App>,
    which: Option<&'static str>,
    act: impl FnOnce(&mut App, &mut Tx) + 'static,
) {
    rt.set_window_key(which);
    rt.update(act);
    settle(rt, 3);
    rt.set_window_key(None);
    settle(rt, 3);
}

/// The requests sent since the last look, but for those for the models an
/// order can hold and for who would get a job.
pub(super) fn sent(s: &mut App) -> Vec<source::Request> {
    let mut sent = wire::calls(s);
    sent.retain(|call| {
        !matches!(
            call,
            source::Request::Choices { .. } | source::Request::Simulation { .. }
        )
    });
    sent
}

/// The queries for the page among them. Nothing else may have been sent.
pub(super) fn asked(rt: &mut Runtime<App>) -> Vec<Value> {
    let mut asked = Vec::new();
    rt.update(|s, _| {
        asked = sent(s)
            .into_iter()
            .map(|call| match call {
                source::Request::Page(request) => serde_json::to_value(&request.query).unwrap(),
                other => panic!("only the page is asked for here, not {other:?}"),
            })
            .collect();
    });
    asked
}

/// Routing answers a read that repeats the page shown, as it is made each
/// time the page comes into sight, with the same page. A press that waits
/// for its reply is left for the test to answer.
pub(super) fn refresh(rt: &mut Runtime<App>) {
    let query = |call: &source::Request| match call {
        source::Request::Page(request) => serde_json::to_value(&request.query).unwrap(),
        other => panic!("only the page is asked for here, not {other:?}"),
    };
    rt.update(|s, _| {
        let inbox = Shown::peek(&s.data.routing_page);
        let mut calls = inbox.calls.iter().flatten();
        let waits = calls.any(|call| {
            matches!(call, source::Request::Page(_)) && query(call).get("change").is_some()
        });
        if waits || inbox.draft().off().is_some() {
            return;
        }
        for call in sent(s) {
            let drafted = query(&call).get("edits").is_some();
            let same = sample(if drafted { PAGE_CHANGE } else { PAGE });
            if let source::Request::Page(request) = call {
                wire::answer_page(s, request.id, &same);
            }
        }
    });
    settle(rt, 3);
}

/// Answers the one request for the page there is with `page`.
#[track_caller]
pub(super) fn answer(rt: &mut Runtime<App>, page: &Value) {
    let page = page.clone();
    rt.update(move |s, _| {
        let (id, _) = wire::page_asked(sent(s));
        wire::answer_page(s, id, &page);
    });
    settle(rt, 3);
}

/// The same request fails.
#[track_caller]
pub(super) fn fail(rt: &mut Runtime<App>, failure: Failure) {
    rt.update(move |s, _| {
        let (id, _) = wire::page_asked(sent(s));
        wire::fail_page(s, id, failure);
    });
    settle(rt, 3);
}

/// A press in window `which` on a model's rule.
#[track_caller]
pub(super) fn press_never(rt: &mut Runtime<App>, which: Option<&'static str>) {
    rt.update(move |s, _| assert!(presses::press(s, which, &never(), By::Press)));
    settle(rt, 3);
}

/// Routing stops, or serves the page again. While it is away Subconscious
/// doesn't list its settings either.
pub(super) fn routing_serves(rt: &mut Runtime<App>, serves: bool) {
    rt.update(move |s, _| {
        let modules = if serves {
            vec![wire::both()]
        } else {
            Vec::new()
        };
        s.data.apply_module_names(wire::names(modules));
        let rows = s.data.settings.modules.as_mut().unwrap().as_mut().unwrap();
        if serves {
            rows.modules = wire::rows(true).modules;
        } else {
            rows.modules.clear();
        }
    });
    settle(rt, 3);
}

pub(super) fn holds(rt: &Runtime<App>) -> bool {
    rt.state.data.routing_page.draft().holds_change()
}

pub(super) fn pane(rt: &Runtime<App>, which: Option<&str>) -> u64 {
    settings_pane(&rt.state, which).expect("the window shows Settings")
}

pub(super) fn part(rt: &Runtime<App>, name: &str) -> String {
    part_key(pane(rt, FIRST), name)
}

/// Whether the first window draws the element with this key.
pub(super) fn draws(rt: &Runtime<App>, key: &str) -> bool {
    rect_of(rt, key).is_some()
}

pub(super) fn says(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// Whether the control with this key is drawn and takes a press.
#[track_caller]
pub(super) fn works(rt: &Runtime<App>, key: &str) -> bool {
    let elements = rt.elements();
    let control = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} isn't drawn"));
    // One that is off for a moment keeps the keyboard.
    control.focusable && !control.disabled
}

#[track_caller]
pub(super) fn click_on(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} isn't drawn"));
    click(rt, rect);
    settle(rt, 3);
}

pub(super) fn push(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

pub(super) fn focused(rt: &Runtime<App>) -> Option<String> {
    let focused = rt.elements().into_iter().find(|e| e.focused)?;
    focused.key.map(|key| key.to_string())
}

/// Shows `tab` in the first window by a press on it.
#[track_caller]
pub(super) fn show_tab(rt: &mut Runtime<App>, tab: Tab) {
    let key = tabs::tab_key(pane(rt, FIRST), tab);
    click_on(rt, &key);
    assert_eq!(shown(&rt.state, FIRST), Some(tab));
    refresh(rt);
}

/// A press in window `which` that sets the value at `path` in Settings' own
/// draft. Returns whether it was taken.
pub(super) fn stage(
    rt: &mut Runtime<App>,
    which: Option<&'static str>,
    path: &str,
    value: Value,
) -> bool {
    let path = path.to_owned();
    let mut took = false;
    rt.update(|s, _| {
        let target = fields::target(s, &super::key(), &path);
        took = act_stage(s, which, &target, EditAction::Set(value));
    });
    settle(rt, 3);
    took
}

/// Settings holds a change of the module's settings at `level`, beside
/// those for everywhere.
pub(super) fn hold_at(rt: &mut Runtime<App>, level: Level) -> DraftKey {
    let key = DraftKey::new(module(), level);
    let at = key.clone();
    rt.update(move |s, _| {
        let everywhere = super::key();
        let mut forms = s.data.settings.draft_forms(&everywhere).unwrap();
        forms.stage(STRATEGY, EditAction::Set(json!("sticky")));
        let drafts = &mut s.data.settings.drafts;
        let draft = drafts.remove(&everywhere).unwrap();
        assert!(!draft.is_empty());
        drafts.insert(at, draft);
    });
    settle(rt, 3);
    key
}
