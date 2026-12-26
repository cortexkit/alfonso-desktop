use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::history::{History, Shown};
use alfonso_core::wire::{Op, snapshot::Update, user_notices as notices};
use rune::PointerButton;
use serde_json::{Value, json};

use super::*;
use crate::dialog::Dialog;
use crate::notices_panel::{SURFACE as NOTICES, TRIGGER};
use crate::panes::ask_dialog;

const BACK: &str = "go-back";
const FORWARD: &str = "go-forward";
const READIED: &str = "Press again to answer";

fn hit(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} should be drawn"));
    click(rt, rect);
}

fn go(rt: &mut Runtime<App>, forward: bool) {
    if cfg!(target_os = "macos") {
        press_with(
            rt,
            Key::Command(if forward { ']' } else { '[' }),
            Mods {
                cmd: true,
                logo: true,
                ..Mods::default()
            },
        );
    } else {
        press_with(
            rt,
            if forward { Key::Right } else { Key::Left },
            Mods {
                alt: true,
                ..Mods::default()
            },
        );
    }
}

fn arrow(rt: &Runtime<App>, key: &str, enabled: bool) {
    let drawn = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .expect("history arrow is drawn");
    assert_eq!(drawn.role, "button");
    assert_eq!(
        drawn.label.as_deref(),
        Some(if key == BACK { "Go back" } else { "Go forward" })
    );
    assert_eq!(
        drawn.focusable, enabled,
        "{key} has the wrong enabled state"
    );
}

fn page(rt: &mut Runtime<App>, title: &'static str) {
    rt.update(move |s, tx| {
        let id = s
            .views()
            .iter()
            .find(|view| view.title() == title)
            .unwrap()
            .id
            .clone();
        s.open_view(&id, tx);
    });
    rt.frame(0.);
}

fn change_alfonso(rt: &mut Runtime<App>) -> (String, String) {
    let was = rt.state.windows.first().focus.clone();
    let (at, next) = crate::rail::order(&rt.state.model, None)
        .into_iter()
        .enumerate()
        .find(|(_, agent)| agent.id != was)
        .map(|(at, agent)| (at, agent.id.clone()))
        .expect("another Fonso in the sample");
    press_key(
        rt,
        Key::Command(char::from_digit((at + 1) as u32, 10).unwrap()),
    );
    assert_eq!(
        rt.state.current_agent(crate::state::FIRST),
        Some(next.as_str())
    );
    (was, next)
}

fn retrace_page_and_alfonso(rt: &mut Runtime<App>) {
    arrow(rt, BACK, false);
    arrow(rt, FORWARD, false);
    let (was, next) = change_alfonso(rt);
    page(rt, "Chats");
    go(rt, false);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Focus");
    assert_eq!(*rt.state.windows.first().focus, next);
    assert_eq!(
        rt.state.current_agent(crate::state::FIRST),
        Some(next.as_str())
    );
    hit(rt, BACK);
    assert_eq!(*rt.state.windows.first().focus, was);
    assert_eq!(
        rt.state.current_agent(crate::state::FIRST),
        Some(was.as_str())
    );
    arrow(rt, BACK, false);
    arrow(rt, FORWARD, true);
    hit(rt, FORWARD);
    assert_eq!(*rt.state.windows.first().focus, next);
    go(rt, true);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Chats");
    arrow(rt, FORWARD, false);
}

#[test]
fn changing_page_and_alfonso_are_steps_the_keys_and_both_frames_arrows_retrace() {
    for frame in [state::Frame::Own, state::Frame::Kit] {
        let mut rt = window_of((1400., 900.));
        rt.update(move |s, _| *s.frame = frame);
        settle(&mut rt, 2);
        retrace_page_and_alfonso(&mut rt);
    }
}

fn take_a_new_step(rt: &mut Runtime<App>) {
    go(rt, false);
    arrow(rt, FORWARD, true);
    page(rt, "Fleet");
    arrow(rt, FORWARD, false);
    go(rt, true);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Fleet");
}

// A short menu under a control (a room's menu) is not a reading: while it is
// open neither arrow can step, and both can again once it has closed.
#[test]
fn an_open_menu_makes_history_wait() {
    let mut rt = window_of((1400., 900.));
    page(&mut rt, "Chats");
    arrow(&rt, BACK, true);
    assert!(rt.state.can_go(crate::state::FIRST, false));
    rt.update(|s, _| {
        *s.windows.first_mut().menu = Some(crate::menu::Opened::new(
            "nowhere".into(),
            "A menu",
            Vec::new(),
        ));
    });
    rt.frame(0.);
    assert!(
        !rt.state.can_go(crate::state::FIRST, false),
        "an open menu must block history"
    );
    arrow(&rt, BACK, false);
    rt.update(|s, _| *s.windows.first_mut().menu = None);
    rt.frame(0.);
    assert!(rt.state.can_go(crate::state::FIRST, false));
    arrow(&rt, BACK, true);
}

#[test]
fn a_new_step_after_back_erases_forward_and_disables_its_arrow() {
    let mut rt = window_of((1400., 900.));
    page(&mut rt, "Chats");
    take_a_new_step(&mut rt);
}

#[test]
fn focus_moving_between_panes_or_groups_and_the_fleet_arriving_are_not_steps() {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        s.show_page("Transcripts");
        for (group, _) in s.place().groups {
            s.edit_shown(|page| page.edit_root(|root| root.set_agent(group, "")));
        }
        s.windows.first_mut().pages.history = History::default();
    });
    rt.frame(0.);
    rt.update(|s, _| {
        let agents: Vec<_> = s.model.agents.iter().map(|a| a.id.clone()).collect();
        s.edit_shown(|page| page.edit_root(|root| root.fill_agents(&agents)));
    });
    rt.frame(0.);
    arrow(&rt, BACK, false);
    let in_first = rt.state.place().groups[0].1.clone();
    let in_second = rt.state.place().groups[1].1.clone();
    press_key(&mut rt, Key::Tab);
    press_key(&mut rt, Key::Tab);
    assert_eq!(*rt.state.windows.first().focus, in_first);
    press_key(&mut rt, Key::Tab);
    assert_eq!(*rt.state.windows.first().focus, in_second);
    arrow(&rt, BACK, false);
    go(&mut rt, false);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Chats");
    assert_eq!(*rt.state.windows.first().focus, in_second);
}

fn seed_ask(rt: &mut Runtime<App>) -> String {
    let mut id = String::new();
    rt.update(|s, _| {
        crate::ask_scene(s, crate::AskScene::Plain);
        let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
            panic!("the ask fixture opens");
        };
        id.clone_from(&opened.id);
        s.close_dialog(crate::state::FIRST);
    });
    rt.frame(0.);
    id
}

fn open_ask(rt: &mut Runtime<App>, id: &str) {
    rt.update(|s, _| {
        assert!(ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            id
        ))
    });
    settle(rt, 2);
    assert_ask(rt, id);
}

fn assert_ask(rt: &Runtime<App>, id: &str) {
    assert!(
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(opened)) if opened.id == id),
        "history should have reopened the ask"
    );
}

fn retrace_ask(rt: &mut Runtime<App>, id: &str) {
    hit(rt, "dialog-close");
    assert!(rt.state.windows.first().dialog.is_none());
    go(rt, false);
    assert_ask(rt, id);
    assert_eq!(keyboard_at(rt).as_deref(), Some(crate::dialog::SURFACE));
    go(rt, false);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "back before the ask opened closes it"
    );
    go(rt, true);
    assert_ask(rt, id);
}

#[test]
fn an_asks_open_and_close_are_steps_and_history_keys_work_inside_it() {
    let mut rt = window_of((1400., 900.));
    let id = seed_ask(&mut rt);
    open_ask(&mut rt, &id);
    retrace_ask(&mut rt, &id);
}

fn seed_notices(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let at = s.model.now;
        let reply = json!({ "result": { "notices": [{
            "id": 41, "senderId": "scout", "senderKind": "agent", "senderName": "Scout",
            "title": "A new notice", "body": "The build is ready to inspect.",
            "requestedSeverity": "normal", "severity": "normal", "state": "unread",
            "createdAt": at, "updatedAt": at,
        }] }});
        let mut page = notices::page(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert_eq!(page.notices.len(), 1, "the unread notice is held");
        page.next_cursor = Some("older-notices".into());
        s.data.notices.apply(Update::All {
            rows: vec![notices::FirstPage(page)],
            at: None,
        });
        s.notice_calls = Some(crate::source::NoticeCalls::default());
    });
    rt.frame(0.);
}

fn close_and_reopen_notices(rt: &mut Runtime<App>) {
    hit(rt, TRIGGER);
    assert!(rt.state.windows.first().notices_panel.is_open());
    rt.update(|s, _| {
        let read = s.data.notices.reading_more();
        let page = notices::Page {
            notices: vec![],
            mutes: vec![],
            next_cursor: Some("next-older-notices".into()),
        };
        s.data.notices.more(read, Ok(page));
    });
    hit(rt, TRIGGER);
    assert!(!rt.state.windows.first().notices_panel.is_open());
    go(rt, false);
    assert!(
        rt.state.windows.first().notices_panel.is_open(),
        "history should have reopened Notices"
    );
    assert_eq!(keyboard_at(rt).as_deref(), Some(NOTICES));
}

#[test]
fn back_after_closing_notices_reopens_them_with_the_keyboard_inside() {
    let mut rt = window_of((1400., 900.));
    seed_notices(&mut rt);
    close_and_reopen_notices(&mut rt);
}

fn close_only_the_ask(rt: &mut Runtime<App>, id: &str) {
    assert!(rt.state.windows.first().notices_panel.is_open());
    let showing = rt.state.windows.first().notices_panel.showing();
    open_ask(rt, id);
    go(rt, false);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(rt.state.windows.first().notices_panel.is_open());
    assert_eq!(
        rt.state.windows.first().notices_panel.showing(),
        showing,
        "Notices reopened instead of staying"
    );
    assert_eq!(keyboard_at(rt).as_deref(), Some(NOTICES));
}

#[test]
fn back_from_an_ask_over_notices_keeps_the_panel_open_and_closes_only_the_ask() {
    let mut rt = window_of((1400., 900.));
    let id = seed_ask(&mut rt);
    seed_notices(&mut rt);
    hit(&mut rt, TRIGGER);
    close_only_the_ask(&mut rt, &id);
}

#[test]
fn the_command_list_blocks_both_history_keys_and_arrows_without_losing_its_query() {
    let mut rt = window_of((1400., 900.));
    page(&mut rt, "Chats");
    page(&mut rt, "Fleet");
    go(&mut rt, false);
    arrow(&rt, BACK, true);
    arrow(&rt, FORWARD, true);
    press_key(&mut rt, Key::Command('k'));
    let query = "misty observatory";
    press_text(&mut rt, query);
    assert!(
        !rt.state.can_go(crate::state::FIRST, false) && !rt.state.can_go(crate::state::FIRST, true),
        "the command list must block history"
    );
    arrow(&rt, BACK, false);
    arrow(&rt, FORWARD, false);
    go(&mut rt, false);
    go(&mut rt, true);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Chats");
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::Commands(_))
    ));
    assert_eq!(keyboard_at(&rt).as_deref(), Some("command-query"));
    assert!(
        rt.elements()
            .iter()
            .any(|elem| elem.text.as_deref() == Some(query))
    );
    hit(&mut rt, BACK);
    // The modal treats a press there as outside, not as a history step.
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Chats");
    arrow(&rt, BACK, true);
    arrow(&rt, FORWARD, true);
    hit(&mut rt, BACK);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Focus");
    go(&mut rt, true);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Chats");
}

#[test]
fn back_to_a_gone_ask_skips_it_and_every_reading_above_but_restores_the_view() {
    let mut rt = window_of((1400., 900.));
    let id = seed_ask(&mut rt);
    seed_notices(&mut rt);
    rt.update(|s, _| {
        assert!(ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id
        ));
        let mut target = s.place();
        // In this window Notices always sit below an ask. Seed the opposite
        // order to check that replay stops rather than skipping a missing reading.
        target.dialogs.push(Shown::Notices);
        s.close_dialog(crate::state::FIRST);
        s.show_page("Focus");
        s.windows.first_mut().pages.history = History::default();
        s.windows.first_mut().pages.history.note(target);
        s.note_place();
        s.model.asks.retain(|ask| ask.id != id);
    });
    rt.frame(0.);
    go(&mut rt, false);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Asks");
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(
        !rt.state.windows.first().notices_panel.is_open(),
        "a reading above the gone ask must not open"
    );
}

type AskWrites = Rc<RefCell<Vec<(Op, Value)>>>;

fn record_ask_writes(rt: &mut Runtime<App>) -> AskWrites {
    let writes = AskWrites::default();
    let sink = writes.clone();
    rt.update(move |s, _| {
        s.model.source = alfonso_core::model::Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.wire = Some(Box::new(move |_, send| {
            sink.borrow_mut().push((send.op, send.params.clone()));
            Some(Ok(None))
        }));
    });
    rt.frame(0.);
    writes
}

#[test]
fn a_history_walk_sends_no_writes_and_reopening_the_ask_readies_nothing() {
    let mut rt = window_of((1400., 900.));
    let writes = record_ask_writes(&mut rt);
    seed_notices(&mut rt);
    retrace_page_and_alfonso(&mut rt);
    // Moving the keyboard in the four chat groups doesn't add a step.
    for _ in 0..3 {
        press_key(&mut rt, Key::Tab);
    }
    take_a_new_step(&mut rt);

    let id = seed_ask(&mut rt);
    open_ask(&mut rt, &id);
    hit(&mut rt, "option-1");
    assert!(
        top_of(&rt, READIED).is_some(),
        "the initial press should ready the option"
    );
    retrace_ask(&mut rt, &id);
    assert!(
        top_of(&rt, READIED).is_none(),
        "history restored a readied answer"
    );
    hit(&mut rt, "dialog-close");
    close_and_reopen_notices(&mut rt);
    close_only_the_ask(&mut rt, &id);

    // Opening the panel reads an older page when one is due, and closing it
    // lets go of what was read. It doesn't open an unread notice or write
    // anything on the person's behalf.
    let notices = rt.state.notice_calls.as_ref().unwrap();
    assert_eq!(notices.older, ["older-notices", "older-notices"]);
    assert!(notices.actions.is_empty(), "history changed a notice");
    assert!(
        writes.borrow().is_empty(),
        "history sent a request about an ask"
    );
}

#[test]
fn an_arrow_over_an_ask_navigates_without_writing_but_a_press_beside_it_only_closes() {
    for frame in [state::Frame::Own, state::Frame::Kit] {
        let mut rt = window_of((1400., 900.));
        rt.update(move |s, _| *s.frame = frame);
        let writes = record_ask_writes(&mut rt);
        let id = seed_ask(&mut rt);
        open_ask(&mut rt, &id);
        hit(&mut rt, "option-1");
        assert!(top_of(&rt, READIED).is_some());
        hit(&mut rt, BACK);
        assert!(rt.state.windows.first().dialog.is_none());
        assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Asks");
        arrow(&rt, FORWARD, true);
        hit(&mut rt, FORWARD);
        assert_ask(&rt, &id);
        assert!(top_of(&rt, READIED).is_none());

        let [x, y, w, h] = rect_of(&rt, BACK).unwrap();
        click(&mut rt, [x + w, y, 2., h]);
        assert!(rt.state.windows.first().dialog.is_none());
        assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Asks");
        arrow(&rt, FORWARD, false);
        go(&mut rt, false);
        assert_ask(&rt, &id);
        assert!(writes.borrow().is_empty());
    }
}

#[test]
fn the_mouse_history_buttons_work_over_the_body_and_over_an_ask() {
    let mut rt = window_of((1400., 900.));
    let id = seed_ask(&mut rt);
    open_ask(&mut rt, &id);
    let mut press = |button| {
        rt.button_down(700., 230., button);
        rt.button_up(700., 230., button);
        rt.frame(0.);
        rt.state.windows.first().dialog.is_some()
    };
    assert!(!press(PointerButton::Back));
    assert!(press(PointerButton::Forward));
}

/// A mouse's side buttons step through history wherever the pointer is on a
/// page: over a chat, over the rail, over the title bar and over a pane's
/// empty space.
#[test]
fn the_mouse_history_buttons_work_anywhere_on_a_page() {
    let mut rt = window_of((1400., 900.));
    page(&mut rt, "Chats");
    page(&mut rt, "Focus");
    for (x, y) in [
        (700., 450.),
        (30., 300.),
        (700., 12.),
        (1300., 700.),
        (400., 880.),
    ] {
        rt.button_down(x, y, PointerButton::Back);
        rt.button_up(x, y, PointerButton::Back);
        rt.frame(0.);
        assert_eq!(
            rt.state.view_of(crate::state::FIRST).title(),
            "Chats",
            "Back at ({x}, {y}) did not go back"
        );
        rt.button_down(x, y, PointerButton::Forward);
        rt.button_up(x, y, PointerButton::Forward);
        rt.frame(0.);
        assert_eq!(
            rt.state.view_of(crate::state::FIRST).title(),
            "Focus",
            "Forward at ({x}, {y}) did not go forward"
        );
    }
}

#[test]
fn history_keys_work_while_a_message_box_holds_the_keyboard_and_keep_its_draft() {
    let mut rt = window_of((1400., 900.));
    page(&mut rt, "Chats");
    page(&mut rt, "Focus");
    let agent = focus_message_box(&mut rt);
    let text = "Keep these words for later";
    press_text(&mut rt, text);
    go(&mut rt, false);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Chats");
    go(&mut rt, true);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Focus");
    assert_eq!(rt.state.composer(&agent).unwrap().draft.text, text);
    focus_message_box(&mut rt);
    assert!(
        rt.elements()
            .iter()
            .any(|elem| elem.text.as_deref() == Some(text))
    );
}

#[test]
fn a_window_keeps_only_its_fifty_latest_steps() {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| crate::pages::scene_add(s, "Blank"));
    rt.frame(0.);
    for step in 1..=60 {
        page(&mut rt, if step % 2 == 0 { "Blank" } else { "Fleet" });
    }
    for _ in 0..50 {
        assert!(rt.state.can_go(crate::state::FIRST, false));
        go(&mut rt, false);
    }
    arrow(&rt, BACK, false);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Blank");
    assert!(rt.state.can_go(crate::state::FIRST, true));
}

/// The first pane of the window's page that holds tabs, and its tabs.
fn tabbed_pane(rt: &Runtime<App>) -> (u64, Vec<crate::views::Component>) {
    alfonso_core::history::PaneTab::of(&rt.state.view_of(crate::state::FIRST).root)
        .into_iter()
        .next()
        .map(|tab| (tab.pane, tab.tabs))
        .expect("the Focus page has a pane holding tabs")
}

fn shown_tab(rt: &Runtime<App>, pane: u64) -> crate::views::Component {
    alfonso_core::history::PaneTab::of(&rt.state.view_of(crate::state::FIRST).root)
        .into_iter()
        .find(|tab| tab.pane == pane)
        .expect("the pane still holds tabs")
        .shown
}

fn tab_key(pane: u64, tab: crate::views::Component) -> String {
    format!("tab-{pane}-{}", tab.tab_title().to_lowercase())
}

#[test]
fn a_panes_tab_switches_by_pointer_and_key_are_steps_back_and_forward_retrace() {
    let mut rt = window_of((1400., 900.));
    let (pane, tabs) = tabbed_pane(&rt);
    let first = shown_tab(&rt, pane);
    let others: Vec<_> = tabs.iter().copied().filter(|tab| *tab != first).collect();
    let (second, third) = (others[0], others[1]);
    arrow(&rt, BACK, false);
    // Two switches in a row are one step: Back shows the tab before them.
    hit(&mut rt, &tab_key(pane, second));
    assert_eq!(shown_tab(&rt, pane), second);
    hit(&mut rt, &tab_key(pane, third));
    assert_eq!(shown_tab(&rt, pane), third);
    arrow(&rt, BACK, true);
    go(&mut rt, false);
    assert_eq!(
        shown_tab(&rt, pane),
        first,
        "Back shows the tab before the switches"
    );
    arrow(&rt, BACK, false);
    arrow(&rt, FORWARD, true);
    // Going forward is no new step either: Back is there again, and
    // Forward is spent.
    go(&mut rt, true);
    assert_eq!(shown_tab(&rt, pane), third);
    arrow(&rt, BACK, true);
    arrow(&rt, FORWARD, false);
    // A switch by the keyboard after going forward is a step of its own.
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(pane), false));
    rt.frame(0.);
    press_key(&mut rt, Key::Text("t".into()));
    let keyed = shown_tab(&rt, pane);
    assert_ne!(keyed, third, "t shows the pane's next tab");
    go(&mut rt, false);
    assert_eq!(shown_tab(&rt, pane), third);
    go(&mut rt, false);
    assert_eq!(shown_tab(&rt, pane), first);
    go(&mut rt, true);
    go(&mut rt, true);
    assert_eq!(shown_tab(&rt, pane), keyed);
}

#[test]
fn history_does_not_reopen_a_closed_page_and_can_step_past_it() {
    use alfonso_core::views::PageAction;

    let mut rt = window_of((1400., 900.));
    page(&mut rt, "Fleet");
    page(&mut rt, "Chats");
    // Closing Transcripts shows its left neighbour, Focus.
    rt.update(|s, tx| crate::pages::act(s, PageAction::Close, tx));
    rt.frame(0.);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Focus");
    // A closed page leaves the window's history, so Back skips it.
    go(&mut rt, false);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Fleet");
    go(&mut rt, true);
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).title(),
        "Focus",
        "forward returns to the view that was actually showing on the earlier step"
    );
    assert!(
        rt.state.pages.can_reopen(),
        "history did not reopen or consume the closed page"
    );
}
