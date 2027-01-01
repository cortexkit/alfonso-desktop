use super::*;
use alfonso_core::gate::Gate;
use alfonso_core::wire::{
    Op,
    snapshot::Update,
    user_notices::{FirstPage, Page, State},
};
use rune::{Mods, Runtime};
use serde_json::json;

use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::source::NoticeCalls;

#[path = "waiting_tests.rs"]
mod waiting_tests;

const BODY: &str = "The first line is a preview.\nThe second line is visible too.\nThe third line is only visible when open.\nThe final line is part of the full notice.";

fn notice(id: u64, now: i64, unread: bool) -> Notice {
    let value = json!({ "result": { "notices": [{
        "id": id, "senderId": "scout", "senderName": "Scout", "senderKind": "agent",
        "title": format!("Notice {id}"), "body": BODY, "key": "build:summary",
        "requestedSeverity": "urgent", "severity": "urgent",
        "state": if unread { "unread" } else { "read" }, "createdAt": now, "updatedAt": now,
    }] }});
    alfonso_core::wire::user_notices::page(&serde_json::to_vec(&value).unwrap())
        .unwrap()
        .notices
        .remove(0)
}

fn hold(s: &mut App, notices: Vec<Notice>, mutes: Vec<Mute>, next: Option<&str>) {
    s.data.notices.apply(Update::All {
        rows: vec![FirstPage(Page {
            notices,
            mutes,
            next_cursor: next.map(str::to_owned),
        })],
        at: None,
    });
}

fn prepared() -> Runtime<App> {
    let mut rt = window_of((900., 620.));
    rt.update(|s, tx| {
        crate::pane_alone(s, crate::views::Component::Board);
        tx.focus(crate::holder::pane_key(2), false);
        let now = s.model.now;
        hold(
            s,
            vec![notice(3, now, true), notice(2, now - 86_400_000 * 3, false)],
            Vec::new(),
            None,
        );
        s.notice_calls = Some(NoticeCalls::default());
    });
    settle(&mut rt, 3);
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    rt
}

fn event(rt: &mut Runtime<App>, key: Key, shift: bool, repeat: bool) {
    let ev = KeyEvent {
        mods: Mods {
            shift,
            cmd: matches!(key, Key::Command(_)),
            ..Mods::default()
        },
        key,
    };
    if repeat {
        rt.repeat_key(ev);
    } else {
        rt.key(ev);
    }
    rt.frame(0.);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    event(rt, key, false, false);
}
fn letter(rt: &mut Runtime<App>, text: &str) {
    press(rt, Key::Text(text.into()));
}
fn shortcut(rt: &mut Runtime<App>) {
    event(rt, Key::Command('N'), true, false);
}
fn hit(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("missing {key}"));
    click(rt, rect);
}
fn focused(rt: &mut Runtime<App>) -> Option<String> {
    let mut was = None;
    rt.update(|_, tx| was = tx.focused().map(str::to_owned));
    rt.frame(0.);
    was
}
fn open(rt: &mut Runtime<App>) {
    hit(rt, TRIGGER);
    settle(rt, 2);
    assert!(rect_of(rt, SURFACE).is_some());
}
fn sent(rt: &Runtime<App>) -> &[(Op, serde_json::Value)] {
    &rt.state.notice_calls.as_ref().unwrap().actions
}
fn panel(rt: &Runtime<App>) -> &rules::Panel {
    &rt.state
        .windows
        .first()
        .notices_panel
        .open
        .as_ref()
        .unwrap()
        .panel
}

const BODY_KEY: &str = "notice-3-body";
const BODY_MORE: &str = "notice-3-more";

fn measured_body(rt: &Runtime<App>) -> Option<f32> {
    rt.state
        .windows
        .first()
        .notices_panel
        .open
        .as_ref()?
        .body_heights
        .get(&3)
        .copied()
}

fn body_window(body: &str) -> Runtime<App> {
    let mut rt = window_of((900., 700.));
    rt.set_font_families("Inter", "ui-monospace");
    let body = body.to_owned();
    rt.update(move |s, _| {
        s.set_shown_root(alfonso_core::views::Node::pane(
            1,
            crate::views::Component::Empty,
        ));
        s.model.agents.clear();
        let mut row = notice(3, s.model.now, false);
        row.body = Some(body);
        hold(s, vec![row], Vec::new(), None);
    });
    rt.update(toggle);
    for _ in 0..20 {
        if measured_body(&rt).is_some() {
            break;
        }
        rt.frame(0.);
    }
    assert!(
        measured_body(&rt).is_some(),
        "the notice body was not measured"
    );
    rt
}

/// A said message arrives with its text as both title and body, the title
/// cut in mid-word; the row draws the text once, folded like a body.
#[test]
fn a_said_message_shows_its_words_once() {
    let said = "Since this morning's power cut, orders aren't being sent to the kitchen list. The cause is a mistake in the slip printer. When the page asks where a batch of cakes is, one sold-out cake makes the printer refuse the whole batch.";
    let mut rt = body_window(said);
    rt.update(|s, _| {
        let mut row = notice(3, s.model.now, false);
        row.title = said.chars().take(120).collect();
        row.body = Some(said.to_owned());
        hold(s, vec![row], Vec::new(), None);
    });
    settle(&mut rt, 4);
    let shown: Vec<String> = rt
        .elements()
        .into_iter()
        // A folded body also lays out an invisible copy to measure its full
        // height; that copy is never seen or read, so it doesn't count.
        .filter(|e| !e.exiting && !e.key.as_deref().is_some_and(|k| k.ends_with("-natural")))
        .filter_map(|e| e.text)
        .filter(|text| text.starts_with("Since this morning"))
        .collect();
    assert_eq!(
        shown,
        vec![said.to_owned()],
        "the said message's words show more than once"
    );
    assert!(rect_of(&rt, BODY_KEY).is_some());
}

#[test]
fn a_fitting_notice_body_has_no_show_all() {
    assert_eq!(rules::fold_words(scenes::FITTING, false), Some("Show all"));
    let rt = body_window(scenes::FITTING);
    assert!(
        rect_of(&rt, BODY_MORE).is_none(),
        "a fitting notice body still offers Show all (measured {:?})",
        measured_body(&rt),
    );
    assert_eq!(
        rect_of(&rt, BODY_KEY).unwrap()[3],
        measured_body(&rt).unwrap()
    );
}

#[test]
fn a_cut_notice_body_keeps_show_all() {
    assert_eq!(rules::fold_words(scenes::CUT, false), Some("Show all"));
    let rt = body_window(scenes::CUT);
    assert!(
        rect_of(&rt, BODY_MORE).is_some(),
        "a cut notice body lost Show all"
    );
    assert!(rect_of(&rt, BODY_KEY).unwrap()[3] < measured_body(&rt).unwrap());
}

#[test]
fn a_short_notice_body_that_wraps_past_two_lines_gets_show_all() {
    // Wide letters take three or more lines without reaching the character cutoff.
    let body = "WWWWWWW ".repeat(13);
    assert_eq!(rules::fold_words(&body, false), None);
    let mut rt = body_window(&body);
    assert!(
        rect_of(&rt, BODY_MORE).is_some(),
        "a short but cut notice body does not offer Show all (measured {:?})",
        measured_body(&rt),
    );
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert!(panel(&rt).open.contains(&3));
    assert!(top_of(&rt, "Show less").is_some());
    assert_eq!(
        rect_of(&rt, BODY_KEY).unwrap()[3],
        measured_body(&rt).unwrap()
    );
}

#[test]
fn a_fitting_notice_body_keeps_the_window_quiet_after_an_equal_report() {
    let mut rt = body_window(scenes::FITTING);
    rt.check_live_only(false);
    settle(&mut rt, 48);
    let before = rect_of(&rt, BODY_KEY).unwrap();
    let version = crate::shown::Shown::version(&rt.state.windows.first().notices_panel);
    // The title panel follows the right edge at a fixed width.
    rt.set_viewport((980., 700.), 1.);
    rt.frame(0.);
    let after = rect_of(&rt, BODY_KEY).unwrap();
    assert!(after[0] > before[0]);
    assert_eq!(after[2..], before[2..]);
    settle(&mut rt, 48);
    assert_eq!(
        crate::shown::Shown::version(&rt.state.windows.first().notices_panel),
        version,
        "the equal-height notice report wrote the panel",
    );
    let commits = rt.stats.commits;
    assert_eq!(
        rt.wake_deadline(),
        None,
        "the Notices panel scheduled a wake"
    );
    assert!(
        !rt.frame(1. / 60.),
        "the settled Notices panel asked for a frame"
    );
    assert_eq!(
        rt.stats.commits, commits,
        "the Notices panel rebuilt the window"
    );
}

#[test]
fn the_button_and_shortcut_toggle_only_after_a_read_and_restore_keyboard_focus() {
    let mut absent = window_of((900., 620.));
    shortcut(&mut absent);
    assert!(rect_of(&absent, TRIGGER).is_none());
    assert!(rect_of(&absent, SURFACE).is_none());
    click(&mut absent, [800., 6., 30., 26.]);
    assert!(rect_of(&absent, SURFACE).is_none());

    let mut rt = prepared();
    let prior = focused(&mut rt);
    assert_eq!(prior, Some(crate::holder::pane_key(2)));
    rt.update(|s, _| {
        let rows = s.data.notices.list();
        hold(s, rows, Vec::new(), Some("opening-page"));
    });
    rt.frame(0.);
    open(&mut rt);
    assert_eq!(focused(&mut rt).as_deref(), Some(SURFACE));
    assert_eq!(
        rt.state.notice_calls.as_ref().unwrap().older,
        ["opening-page"]
    );
    hit(&mut rt, TRIGGER);
    assert!(rect_of(&rt, SURFACE).is_none());
    assert_eq!(focused(&mut rt), prior);
    shortcut(&mut rt);
    assert_eq!(focused(&mut rt).as_deref(), Some(SURFACE));
    shortcut(&mut rt);
    assert!(rect_of(&rt, SURFACE).is_none());
    assert_eq!(focused(&mut rt), prior);
    shortcut(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(rect_of(&rt, SURFACE).is_none());
    assert_eq!(focused(&mut rt), prior);
    shortcut(&mut rt);
    click(&mut rt, [50., 100., 10., 10.]);
    assert!(rect_of(&rt, SURFACE).is_none());
    assert_eq!(focused(&mut rt), prior);
}

#[test]
fn today_and_earlier_use_core_order_and_unread_filter_words() {
    let mut rt = prepared();
    open(&mut rt);
    let y = |words| top_of(&rt, words).unwrap_or_else(|| panic!("missing {words}"));
    assert!(y("TODAY") < y("Notice 3"));
    assert!(y("Notice 3") < y("EARLIER"));
    assert!(y("EARLIER") < y("Notice 2"));
    assert!(top_of(&rt, "Urgent").is_some());
    assert!(top_of(&rt, "Scout").is_some());
    assert!(
        top_of(
            &rt,
            &rules::when(
                &rt.state.data.notices.list()[0],
                &day(rt.state.model.now, rt.state.zone()),
                rt.state.zone()
            )
        )
        .is_some()
    );
    hit(&mut rt, rules::UNREAD);
    assert!(top_of(&rt, "Notice 3").is_some());
    assert!(top_of(&rt, "Notice 2").is_none());
    rt.update(|s, _| {
        s.data
            .notices
            .took(&alfonso_core::wire::user_notices::Action::Read(3))
    });
    rt.frame(0.);
    assert!(top_of(&rt, "Nothing unread.").is_some());
}

#[test]
fn a_dialog_opened_above_notices_returns_focus_to_the_panel() {
    let mut rt = prepared();
    let prior = focused(&mut rt);
    shortcut(&mut rt);
    rt.update(|s, _| {
        crate::live_needs_readings(s);
        let id = s.model.asks.first().expect("a recorded ask").id.clone();
        crate::panes::ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id,
        );
    });
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().dialog.is_some());
    assert!(rect_of(&rt, SURFACE).is_some());
    assert_eq!(focused(&mut rt).as_deref(), Some(crate::dialog::SURFACE));
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(focused(&mut rt).as_deref(), Some(SURFACE));
    press(&mut rt, Key::Escape);
    assert_eq!(focused(&mut rt), prior);
}

#[test]
fn a_reopened_notices_watch_keeps_the_first_page_until_its_replacement_answers() {
    use crate::source::Live;
    use crate::source::reach::fake::Recorder;
    use crate::test_support::waiting::hold_reply;
    use alfonso_core::wire::{conn::Conn, snapshot, user_notices};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let daemon = Recorder::new();
    let watch = Op::CoreNoticeWatch.name();
    let list = Op::CoreNoticeList.name();
    let first = daemon.live_events(watch);
    let next = daemon.next_live_events(watch);
    let recorded: serde_json::Value = serde_json::from_str(include_str!(
        "../../fixtures/notice-app-v1/notice-watch.json"
    ))
    .unwrap();
    let resync = |seq| {
        let mut reply = recorded["reply"].clone();
        reply["asOf"]["seq"] = json!(seq);
        reply["cursor"]["seq"] = json!(seq);
        serde_json::to_vec(&reply).unwrap()
    };
    let page = |id| {
        let mut row = recorded["changes"][0]["changed"][0]["row"].clone();
        row["notices"][0]["id"] = json!(id);
        serde_json::to_vec(&json!({"result":row})).unwrap()
    };
    daemon.reply(list, page(31));
    let live = Live::for_avatar_benchmark(Arc::new(|| {}));
    let _service = daemon.serve_all_here(&live);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let follower = runtime.spawn(snapshot::follow(
        Conn::Here(live.document_consumer().unwrap().clone()),
        user_notices::source(),
        tx,
    ));
    first.send(resync(1)).unwrap();
    let mut rt = prepared();
    let mut await_frame = |rt: &mut Runtime<App>, ready: &dyn Fn(&Runtime<App>) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ready(rt) {
            rt.update(|s, _| {
                while let Ok(update) = rx.try_recv() {
                    s.data.apply_notices(update);
                }
            });
            rt.frame(1. / 60.);
            assert!(
                Instant::now() < deadline,
                "the notices watch didn't reach the expected state"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    await_frame(&mut rt, &|rt| {
        rt.state.data.notices.list().iter().any(|n| n.id == 31)
    });
    open(&mut rt);
    let row = row_key(31);
    let bounds = |rt: &Runtime<App>| [rect_of(rt, LIST), rect_of(rt, &row)];
    let before = bounds(&rt);
    assert!(before.iter().all(Option::is_some));

    daemon.replace_reply_when(list, json!({}), &page(32));
    let release = hold_reply(&daemon, list);
    drop(first);
    next.send(resync(2)).unwrap();
    let lists = || daemon.asked().iter().filter(|a| a.method == list).count();
    await_frame(&mut rt, &|_| lists() == 2);
    for _ in 0..66 {
        rt.frame(1. / 60.);
        assert_eq!(bounds(&rt), before);
    }
    let held = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(&row))
        .unwrap();
    assert_eq!(held.opacity, 1.);
    release();
    await_frame(&mut rt, &|rt| rect_of(rt, &row_key(32)).is_some());
    assert!(rect_of(&rt, &row).is_none());
    follower.abort();
}

#[test]
fn vertical_keys_clamp_scroll_and_ask_once_near_the_end() {
    let mut rt = prepared();
    open(&mut rt);
    rt.update(|s, _| {
        let rows = (1..=14)
            .rev()
            .map(|id| notice(id, s.model.now, false))
            .collect();
        hold(s, rows, Vec::new(), Some("next-page"));
    });
    rt.frame(0.);
    press(&mut rt, Key::Up);
    letter(&mut rt, "k");
    assert_eq!(panel(&rt).cursor, Some(14));
    for _ in 0..8 {
        press(&mut rt, Key::Down);
    }
    assert!(rt.state.notice_calls.as_ref().unwrap().older.is_empty());
    letter(&mut rt, "j");
    assert_eq!(rt.state.notice_calls.as_ref().unwrap().older, ["next-page"]);
    for _ in 0..8 {
        press(&mut rt, Key::Down);
    }
    assert_eq!(panel(&rt).cursor, Some(1));
    assert_eq!(rt.state.notice_calls.as_ref().unwrap().older, ["next-page"]);
    let [_, list_top, _, h] = rect_of(&rt, LIST).unwrap();
    let [_, reached, _, row_h] = rect_of(&rt, &row_key(1)).unwrap();
    assert!(reached >= list_top && reached + row_h <= list_top + h + 1.);
    for _ in 0..16 {
        press(&mut rt, Key::Up);
    }
    assert_eq!(panel(&rt).cursor, Some(14));
    let [_, top, _, _] = rect_of(&rt, &row_key(14)).unwrap();
    assert!(top >= list_top && top < list_top + h);
    rt.update(|s, _| {
        let read = s.data.notices.reading_more();
        s.data.notices.more(
            read,
            Ok(Page {
                next_cursor: Some("manual-page".into()),
                ..Page::default()
            }),
        )
    });
    rt.frame(0.);
    rt.update(|_, tx| tx.scroll_to_bottom_instant(LIST));
    rt.frame(0.);
    hit(&mut rt, "notices-more");
    assert_eq!(
        rt.state.notice_calls.as_ref().unwrap().older,
        ["next-page", "manual-page"]
    );
}

/// The older pages are read for the panel alone: once no window shows it they
/// go, so a day of openings holds no more than one.
#[test]
fn closing_the_panel_lets_go_of_the_older_pages() {
    let mut rt = prepared();
    rt.update(|s, _| {
        let now = s.model.now;
        hold(s, vec![notice(3, now, false)], Vec::new(), Some("after-3"));
    });
    rt.frame(0.);
    for _ in 0..2 {
        open(&mut rt);
        rt.update(|s, _| {
            let older = notice(2, s.model.now - 1, false);
            let read = s.data.notices.reading_more();
            let page = Page {
                notices: vec![older],
                next_cursor: Some("after-2".into()),
                ..Page::default()
            };
            s.data.notices.more(read, Ok(page));
        });
        settle(&mut rt, 2);
        assert!(rect_of(&rt, &row_key(2)).is_some(), "open, it stays");
        press(&mut rt, Key::Escape);
        settle(&mut rt, 2);
        let held: Vec<u64> = rt.state.data.notices.list().iter().map(|n| n.id).collect();
        assert_eq!(held, [3]);
    }
    assert_eq!(
        rt.state.notice_calls.as_ref().unwrap().older,
        ["after-3", "after-3"],
        "each opening reads on from the first page"
    );
}

#[test]
fn a_press_among_the_unread_ones_opens_the_notice_where_it_stands() {
    let mut rt = prepared();
    open(&mut rt);
    hit(&mut rt, rules::UNREAD);
    let preview = rect_of(&rt, "notice-3-body").unwrap();
    hit(&mut rt, "notice-3");
    assert_eq!(sent(&rt), [(Op::CoreNoticeRead, json!({"noticeId": 3}))]);
    assert_eq!(rt.state.data.notices.list()[0].state, State::Read);
    settle(&mut rt, 3);
    let whole = rect_of(&rt, "notice-3-body").expect("the notice left as it was opened");
    assert_eq!(whole[..2], preview[..2]);
    assert!(whole[3] > preview[3], "its whole text isn't shown");
    hit(&mut rt, rules::ALL);
    hit(&mut rt, rules::UNREAD);
    assert!(top_of(&rt, "Nothing unread.").is_some());
}

#[test]
fn enter_reveals_the_whole_body_and_reads_only_when_opening_an_unread_notice() {
    let mut rt = prepared();
    open(&mut rt);
    press(&mut rt, Key::Down);
    let preview_h = rect_of(&rt, "notice-3-body").unwrap()[3];
    press(&mut rt, Key::Enter);
    assert!(rect_of(&rt, "notice-3-body").unwrap()[3] > preview_h);
    assert!(top_of(&rt, "Show less").is_some());
    assert_eq!(sent(&rt), [(Op::CoreNoticeRead, json!({"noticeId": 3}))]);
    assert_eq!(rt.state.data.notices.list()[0].state, State::Read);
    press(&mut rt, Key::Enter);
    assert_eq!(rect_of(&rt, "notice-3-body").unwrap()[3], preview_h);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert!(panel(&rt).open.contains(&2));
    assert_eq!(sent(&rt).len(), 1);
}

#[test]
fn r_only_reads_unread_d_dismisses_and_a_held_key_sends_nothing() {
    let mut rt = prepared();
    open(&mut rt);
    press(&mut rt, Key::Down);
    letter(&mut rt, "r");
    letter(&mut rt, "r");
    press(&mut rt, Key::Down);
    letter(&mut rt, "r");
    event(&mut rt, Key::Text("d".into()), false, true);
    assert_eq!(sent(&rt), [(Op::CoreNoticeRead, json!({"noticeId": 3}))]);
    letter(&mut rt, "d");
    assert_eq!(
        sent(&rt)[1],
        (Op::CoreNoticeDismiss, json!({"noticeId": 2}))
    );
    assert!(rect_of(&rt, "notice-2").is_none());
}

#[test]
fn pointer_row_controls_read_and_dismiss_without_toggling_the_text() {
    let mut rt = prepared();
    open(&mut rt);
    press(&mut rt, Key::Down);
    hit(&mut rt, "notice-3-Mark read");
    assert!(!panel(&rt).open.contains(&3));
    hit(&mut rt, "notice-3-Dismiss");
    assert_eq!(
        sent(&rt),
        [
            (Op::CoreNoticeRead, json!({"noticeId": 3})),
            (Op::CoreNoticeDismiss, json!({"noticeId": 3})),
        ]
    );
    assert!(rect_of(&rt, "notice-3").is_none());
}

#[test]
fn m_offers_core_mutes_choosing_sends_and_escape_closes_mutes_before_panel() {
    let mut rt = prepared();
    open(&mut rt);
    press(&mut rt, Key::Down);
    letter(&mut rt, "m");
    let choices = rules::mute_choices(&rt.state.data.notices.list()[0]);
    for (index, (words, _)) in choices.iter().enumerate() {
        assert!(rect_of(&rt, &format!("notice-3-mute-{index}")).is_some());
        assert!(top_of(&rt, words).is_some());
    }
    hit(&mut rt, "notice-3-mute-4");
    assert_eq!(
        sent(&rt),
        [(
            Op::CoreNoticeMute,
            json!({"noticeId": 3, "scope": "prefix", "duration": "7d"})
        )]
    );
    assert!(rect_of(&rt, "notice-3-mute-0").is_none());
    letter(&mut rt, "m");
    assert!(rect_of(&rt, "notice-3-mute-0").is_some());
    press(&mut rt, Key::Escape);
    assert!(rect_of(&rt, "notice-3-mute-0").is_none());
    assert!(rect_of(&rt, SURFACE).is_some());
    press(&mut rt, Key::Escape);
    assert!(rect_of(&rt, SURFACE).is_none());
}

#[test]
fn mark_all_notices_stays_available_for_off_page_count_and_is_quiet_during_one_mark() {
    let mut rt = prepared();
    rt.update(|s, _| {
        let mut rows = s.data.notices.list();
        rows[0].state = State::Read;
        hold(s, rows, Vec::new(), None);
        notice_count(s, 49);
    });
    rt.frame(0.);
    open(&mut rt);
    let through = rt.state.model.now;
    hit(&mut rt, "notices-read-all");
    assert_eq!(rt.state.notice_calls.as_ref().unwrap().read_all, [through]);
    assert!(sent(&rt).is_empty());
    assert_eq!(rt.state.data.notices_unread(), Some(49));
    hit(&mut rt, "notices-read-all");
    assert_eq!(rt.state.notice_calls.as_ref().unwrap().read_all, [through]);
    rt.update(|s, _| *s.data.notices_reading_all = false);
    rt.frame(0.);
    assert!(rect_of(&rt, "notices-read-all").is_some());
    rt.update(|s, _| notice_count(s, 0));
    rt.frame(0.);
    assert!(rect_of(&rt, "notices-read-all").is_none());
}

fn notice_count(s: &mut App, count: u64) {
    crate::shown::ShownBy::apply(&mut s.data.residences, |fleet| {
        fleet.unread_notices = Some(count);
        crate::shown::Change::All
    });
}

#[test]
fn mark_all_notices_can_be_confirmed_by_a_screen_reader_for_its_one_cutoff() {
    use crate::source::screen_reader::played;

    let mut rt = prepared();
    rt.update(|s, _| {
        let mut muted_info = notice(3, s.model.now, true);
        muted_info.muted = true;
        muted_info.severity = alfonso_core::wire::user_notices::Severity::Info;
        hold(s, vec![muted_info], Vec::new(), None);
        notice_count(s, 0);
    });
    rt.frame(0.);
    open(&mut rt);
    played::begin(&mut rt);
    assert!(rt.elements().iter().any(|e| {
        e.key.as_deref() == Some("notices-read-all")
            && e.label.as_deref() == Some("Mark all notices read")
    }));
    let through = rt.state.model.now;
    drop(crate::gate::take_attempted());
    played::activate(&mut rt, "notices-read-all");
    assert!(rt.state.notice_calls.as_ref().unwrap().read_all.is_empty());
    assert_eq!(played::questions(&rt), ["Mark all notices read"]);
    assert_eq!(
        crate::gate::take_attempted(),
        [rules::read_all_operation(through)]
    );
    played::answer(&mut rt, true);
    assert!(played::says_to_press_again(&rt));
    rt.update(move |s, _| {
        let mut rows = s.data.notices.list();
        rows.insert(0, notice(4, through + 1, true));
        hold(s, rows, Vec::new(), None);
    });
    rt.frame(0.);
    played::activate(&mut rt, "notices-read-all");
    assert!(rt.state.notice_calls.as_ref().unwrap().read_all.is_empty());
    assert_eq!(played::questions(&rt), ["Mark all notices read"; 2]);
    played::answer(&mut rt, true);
    played::activate(&mut rt, "notices-read-all");
    assert_eq!(
        rt.state.notice_calls.as_ref().unwrap().read_all,
        [through + 1]
    );
}

#[test]
fn unread_notices_searches_past_empty_pages_instead_of_saying_nothing_unread() {
    let mut rt = prepared();
    rt.update(|s, _| {
        hold(
            s,
            vec![notice(3, s.model.now, false)],
            Vec::new(),
            Some("older"),
        );
        notice_count(s, 1);
    });
    rt.frame(0.);
    open(&mut rt);
    hit(&mut rt, rules::UNREAD);
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Nothing unread.").is_none());
    assert_eq!(rt.state.notice_calls.as_ref().unwrap().older, ["older"]);
    rt.update(|s, _| {
        s.data.notices.more(
            1,
            Ok(Page {
                notices: vec![notice(2, s.model.now - 1, false)],
                next_cursor: Some("last".into()),
                ..Page::default()
            }),
        )
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Nothing unread.").is_none());
    assert_eq!(
        rt.state.notice_calls.as_ref().unwrap().older,
        ["older", "last"]
    );
    rt.update(|s, _| {
        s.data.notices.more(
            2,
            Ok(Page {
                notices: vec![notice(1, s.model.now - 2, true)],
                ..Page::default()
            }),
        )
    });
    settle(&mut rt, 3);
    assert!(rect_of(&rt, "notice-1").is_some());
    assert!(top_of(&rt, "Nothing unread.").is_none());
    assert_eq!(
        rt.state.notice_calls.as_ref().unwrap().older,
        ["older", "last"]
    );
}

#[test]
fn the_foot_lists_mutes_and_unmute_sends_the_named_mute() {
    let mut rt = prepared();
    rt.update(|s, _| {
        let rows = s.data.notices.list();
        let mute = Mute {
            id: 19,
            sender: rows[0].sender.clone(),
            prefix: None,
            label: None,
            until_ms: None,
        };
        hold(s, rows, vec![mute], None);
    });
    rt.frame(0.);
    open(&mut rt);
    assert!(top_of(&rt, "1 mute in force").is_some());
    hit(&mut rt, "notices-mutes");
    assert!(top_of(&rt, "Scout · everything, until you unmute it").is_some());
    hit(&mut rt, "unmute-19");
    assert_eq!(sent(&rt), [(Op::CoreNoticeUnmute, json!({"muteId": 19}))]);
    assert!(
        top_of(&rt, "1 mute in force").is_some(),
        "mutes change with their watch"
    );
}

#[test]
fn refusal_words_show_at_the_foot_without_a_resend() {
    let mut rt = prepared();
    rt.update(|s, _| {
        s.notice_calls.as_mut().unwrap().refuse = Some(alfonso_core::wire::user_notices::refusal(
            "notice.not_found",
            "The notice has already gone.",
        ));
    });
    open(&mut rt);
    press(&mut rt, Key::Down);
    letter(&mut rt, "d");
    assert!(top_of(&rt, "The notice has already gone.").is_some());
    assert!(rect_of(&rt, "notices-note").unwrap()[1] > rect_of(&rt, LIST).unwrap()[1]);
    settle(&mut rt, 8);
    assert_eq!(sent(&rt), [(Op::CoreNoticeDismiss, json!({"noticeId": 3}))]);
    assert!(rect_of(&rt, "notice-3").is_some());
}

#[test]
fn a_script_can_open_and_read_the_text_but_no_notice_press_sends() {
    let mut rt = prepared();
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        let rows = s.data.notices.list();
        let mute = Mute {
            id: 19,
            sender: rows[0].sender.clone(),
            prefix: None,
            label: None,
            until_ms: None,
        };
        hold(s, rows, vec![mute], None);
    });
    rt.frame(0.);
    open(&mut rt);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert!(top_of(&rt, "Show less").is_some());
    assert!(
        sent(&rt).is_empty(),
        "opening text in a window script sent a read"
    );
    letter(&mut rt, "r");
    letter(&mut rt, "d");
    hit(&mut rt, "notice-3-Mark read");
    hit(&mut rt, "notice-3-Dismiss");
    letter(&mut rt, "m");
    hit(&mut rt, "notice-3-mute-0");
    hit(&mut rt, "notices-read-all");
    hit(&mut rt, "notices-mutes");
    hit(&mut rt, "unmute-19");
    assert!(
        sent(&rt).is_empty(),
        "a window script must not send any notice action"
    );
    assert!(rt.state.notice_calls.as_ref().unwrap().read_all.is_empty());
    assert!(
        rt.state
            .data
            .notices
            .list()
            .iter()
            .any(|n| n.id == 3 && n.state == State::Unread)
    );
}

fn with_attachment(unread: bool, scripted: bool) -> Runtime<App> {
    let mut rt = prepared();
    rt.update(|s, _| {
        let mut row = notice(3, s.model.now, unread);
        row.attachments = vec![
            Attachment::Path {
                path: "/Work/notes.md".into(),
                title: None,
                mime: None,
            },
            Attachment::Path {
                path: "/Work/plan.md".into(),
                title: None,
                mime: None,
            },
        ];
        hold(s, vec![row], Vec::new(), None);
        if scripted {
            s.windows.first_mut().gate.look_only();
        }
    });
    rt.frame(0.);
    open(&mut rt);
    rt.update(|s, _| {
        let panel = &mut s
            .windows
            .first_mut()
            .notices_panel
            .open
            .as_mut()
            .unwrap()
            .panel;
        panel.cursor = Some(3);
        panel.open.insert(3);
    });
    rt.frame(0.);
    rt
}

fn is_reading_attachment(rt: &Runtime<App>) -> bool {
    matches!(rt.state.place().dialogs.last(), Some(alfonso_core::history::Shown::Document(alfonso_core::history::Document::File { path, .. })) if path == "/Work/notes.md")
}

#[test]
fn a_press_on_an_unread_notices_attachment_opens_it_and_sends_one_read_mark() {
    let mut rt = with_attachment(true, false);
    hit(&mut rt, "notice-3-attachment-0");
    assert!(is_reading_attachment(&rt));
    assert!(!rt.state.windows.first().notices_panel.is_open());
    assert_eq!(sent(&rt), &[(Op::CoreNoticeRead, json!({"noticeId": 3}))]);
}

/// A Fonso on another computer attached a file there. This computer's file at
/// that path is another one.
#[test]
fn a_paired_fonsos_attachment_is_said_to_be_on_its_computer() {
    use alfonso_core::history::{Document, Shown};
    let mut rt = with_attachment(true, false);
    rt.update(|s, _| {
        let home = ("broca".into(), "studio-session".into());
        s.data.scene_away("scout", "studio", true, &home);
    });
    rt.frame(0.);
    hit(&mut rt, "notice-3-attachment-0");
    let place = rt.state.place();
    let Some(Shown::Document(document)) = place.dialogs.last() else {
        panic!("the attachment opened")
    };
    let there = Document::Elsewhere {
        path: "/Work/notes.md".into(),
        computer: Some("studio".into()),
    };
    assert_eq!(document, &there);
    assert!(rt.state.documents.reads.is_empty());
}

#[test]
fn tab_enter_and_o_open_an_already_read_notices_attachment_without_a_send() {
    let mut rt = with_attachment(false, false);
    press(&mut rt, Key::Tab);
    assert_eq!(panel(&rt).attachment, Some(0));
    press(&mut rt, Key::Tab);
    assert_eq!(panel(&rt).attachment, Some(1));
    event(&mut rt, Key::Tab, true, false);
    assert_eq!(panel(&rt).attachment, Some(0));
    press(&mut rt, Key::Enter);
    assert!(is_reading_attachment(&rt));
    assert!(sent(&rt).is_empty());
    let mut rt = with_attachment(false, false);
    letter(&mut rt, "o");
    assert!(is_reading_attachment(&rt));
    assert!(sent(&rt).is_empty());
}

#[test]
fn a_script_can_open_an_unread_notices_attachment_but_cannot_mark_it_read() {
    let mut rt = with_attachment(true, true);
    hit(&mut rt, "notice-3-attachment-0");
    assert!(is_reading_attachment(&rt));
    assert!(sent(&rt).is_empty());
    assert_eq!(rt.state.data.notices.list()[0].state, State::Unread);
}

/// A system notice's kind can be longer than its row has room for. It is cut
/// short, and the time stays in sight at the row's end.
#[test]
fn a_long_kind_gives_way_and_the_time_stays_in_its_row() {
    let mut rt = prepared();
    rt.update(|s, _| {
        let now = s.model.now;
        let value = json!({ "result": { "notices": [{
            "id": 9, "senderId": "system", "senderName": "system", "senderKind": "system",
            "title": "A long kind", "key": "delivery:refused:1",
            "prefixLabel": "agents whose messages the runner keeps refusing to take from the module that sends them",
            "requestedSeverity": "info", "severity": "info",
            "state": "read", "createdAt": now, "updatedAt": now,
        }] }});
        let long = alfonso_core::wire::user_notices::page(&serde_json::to_vec(&value).unwrap())
            .unwrap()
            .notices
            .remove(0);
        assert!(rules::kind_line(&long).is_some(), "the notice has no kind");
        hold(s, vec![long], Vec::new(), None);
    });
    open(&mut rt);
    let panel = rect_of(&rt, SURFACE).unwrap();
    let when = rect_of(&rt, &format!("{}-when", row_key(9))).expect("the time is drawn");
    assert!(when[2] > 0., "the time has no room");
    assert!(
        when[0] + when[2] <= panel[0] + panel[2],
        "the time runs past the panel's edge: {when:?} in {panel:?}"
    );
}

/// Everything the panel's row of notice `id` shows as words, by the words,
/// with where they stand.
fn words_in(rt: &Runtime<App>, id: u64) -> Vec<(String, [f32; 4])> {
    let row = rect_of(rt, &row_key(id)).unwrap();
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| Some((e.text?, e.rect)))
        .filter(|(_, r)| {
            r[0] >= row[0]
                && r[0] < row[0] + row[2]
                && r[1] >= row[1]
                && r[1] + r[3] <= row[1] + row[3] + 0.5
        })
        .collect()
}

/// A row is as high as its words, whether or not its actions show. They take
/// the place of its date while the pointer or the keyboard is on the row, and
/// nothing else moves.
#[test]
fn a_rows_actions_take_the_place_of_its_date() {
    let mut rt = prepared();
    open(&mut rt);
    let row = |rt: &Runtime<App>, id: u64| rect_of(rt, &row_key(id)).unwrap();
    let at_rest = [row(&rt, 3), row(&rt, 2)];
    let words_at_rest = words_in(&rt, 3);
    let foot = words_at_rest.iter().map(|(_, r)| r[1] + r[3]);
    let foot = foot.fold(0., f32::max);
    let room = at_rest[0][1] + at_rest[0][3] - foot;
    assert!(
        (room - S10).abs() <= 1.,
        "{room} under the row's last words"
    );
    assert!(
        rect_of(&rt, "notice-3-Dismiss").is_none(),
        "a row at rest shows its actions"
    );
    let when = rect_of(&rt, "notice-3-when").expect("a row at rest shows its date");
    // Where the first words under the date's line begin.
    let under = words_at_rest.iter().map(|(_, r)| r[1]);
    let under = under.filter(|top| *top > when[1] + when[3] / 2.);
    let under = under.fold(f32::MAX, f32::min);

    let acting = |rt: &Runtime<App>, how: &str| {
        assert!(rect_of(rt, "notice-3-when").is_none(), "{how}: the date");
        let mut right = at_rest[0][0];
        for label in [rules::MARK_READ, rules::DISMISS, rules::MUTE] {
            let action = rect_of(rt, &format!("notice-3-{label}")).unwrap();
            assert!(action[0] >= right && action[2] > 0., "overlap at {label}");
            assert_eq!(action[3], 24.);
            assert!(
                action[1] >= at_rest[0][1] && action[1] + action[3] <= under + 0.5,
                "{how}: {label} at {action:?} leaves the row or covers the words at {under}"
            );
            right = action[0] + action[2];
        }
        assert!(
            (right - when[0] - when[2]).abs() <= 0.5,
            "{how}: they end at {right}, where the date did"
        );
        assert_eq!([row(rt, 3), row(rt, 2)], at_rest, "{how} moved the rows");
        let now = words_in(rt, 3);
        for (words, at) in words_at_rest.iter().filter(|(_, at)| *at != when) {
            assert!(
                now.iter()
                    .any(|(said, r)| said == words && r[..2] == at[..2]),
                "{how} moved {words:?}"
            );
        }
    };
    let [x, y, _, _] = at_rest[0];
    rt.pointer_move(x + 40., y + 12.);
    settle(&mut rt, 2);
    acting(&rt, "the pointer");
    rt.pointer_move(5., 600.);
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "notice-3-when").is_some());
    press(&mut rt, Key::Down);
    assert_eq!(panel(&rt).cursor, Some(3));
    acting(&rt, "the keyboard");
}

fn resolved_notice(id: u64, now: i64, reason: &str) -> Notice {
    let mut row = notice(id, now, false);
    row.body = None;
    row.state = State::Resolved;
    row.resolution = Some(reason.into());
    row
}

const LONG_REASON: &str = "The flour arrived at both of the shops and the evening checks of the ovens all passed without any repeats at all today.";

/// The resolved box stays inside the column of the row's words and wraps
/// there, in every state of the row, and is as tall as its words: a reason
/// that ends in line breaks is still one line.
#[test]
fn a_resolved_box_stays_in_its_column_and_is_as_tall_as_its_words() {
    let mut rt = prepared();
    rt.update(|s, _| {
        let now = s.model.now;
        let rows = vec![
            resolved_notice(7, now, LONG_REASON),
            resolved_notice(8, now, "Done.\n\n\n"),
        ];
        hold(s, rows, Vec::new(), None);
    });
    open(&mut rt);
    let line = 11. * crate::panes::LINE_HEIGHT;
    // One line of words, with the box's padding and outline above and below.
    let lines = |count: f32| count * line + 4.;
    let check = |rt: &Runtime<App>, state: &str| {
        for (id, words, tall) in [
            (7, format!("Resolved \u{b7} {LONG_REASON}"), lines(2.)),
            (8, "Resolved \u{b7} Done.".to_owned(), lines(1.)),
        ] {
            let tag = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with(&words)))
                .unwrap_or_else(|| panic!("{state}: no resolved box on {id}"))
                .rect;
            // The time ends the row's top line, at the column's right edge, and
            // so do the actions that take its place.
            let when = rect_of(rt, &format!("notice-{id}-when"))
                .or_else(|| rect_of(rt, &format!("{}-actions", row_key(id))))
                .unwrap();
            assert!(
                tag[0] + tag[2] <= when[0] + when[2] + 0.5,
                "{state}: the box on {id} runs past its column: {tag:?}, column ends at {}",
                when[0] + when[2]
            );
            assert!(
                (tag[3] - tall).abs() < 0.5,
                "{state}: the box on {id} is {} tall for {tall} of words",
                tag[3]
            );
        }
    };
    check(&rt, "at rest");
    let [x, y, _, _] = rect_of(&rt, &row_key(7)).unwrap();
    rt.pointer_move(x + 40., y + 12.);
    settle(&mut rt, 2);
    check(&rt, "hovered");
    rt.pointer_move(5., 600.);
    settle(&mut rt, 2);
    press(&mut rt, Key::Down);
    check(&rt, "reached");
    press(&mut rt, Key::Enter);
    assert!(panel(&rt).open.contains(&7));
    check(&rt, "opened");
}

fn said_notice(id: u64, now: i64, agent: &str, body: &str) -> Notice {
    let mut said = notice(id, now, true);
    said.sender.id = agent.into();
    said.title = "Maps 2.14.0 is published.".into();
    said.body = Some(body.into());
    said.message = Some(alfonso_core::wire::user_notices::SaidIn {
        runner: "broca".into(),
        harness: "broca".into(),
        session: "said-session".into(),
        call_key: "ck_said".into(),
        deliver: "desktop".into(),
    });
    said
}

/// A notice said in a chat draws its words as the chat does, as Markdown:
/// no `**` or backticks show, and its first line, which is also its title,
/// shows once.
#[test]
fn a_said_notice_draws_its_markdown_formatted_and_its_first_line_once() {
    let mut rt = prepared();
    rt.update(|s, _| {
        let agent = s.model.agents[1].id.clone();
        hold(
            s,
            vec![said_notice(4, s.model.now, &agent, scenes::SAID)],
            Vec::new(),
            None,
        );
    });
    open(&mut rt);
    settle(&mut rt, 4);
    assert!(rect_of(&rt, "notice-4-body").is_some());
    // The Markdown drawing sets numbers and code apart from the words around
    // them with invisible marks; they are left out to read the words. A
    // closed row that previews the body also lays the Markdown out unseen to
    // measure it; that copy is never seen or read, so it doesn't count.
    let shown: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && !e.path.contains("-natural"))
        .filter_map(|e| e.text)
        .map(|text| text.replace(['\u{2066}', '\u{2069}', '\u{202f}'], ""))
        .collect();
    assert!(
        shown
            .iter()
            .all(|text| !text.contains("**") && !text.contains('`')),
        "Markdown marks are drawn: {shown:?}"
    );
    let first = shown
        .iter()
        .filter(|text| text.contains("Maps 2.14.0 is published"))
        .count();
    assert_eq!(first, 1, "the first line shows {first} times: {shown:?}");
    assert!(
        shown
            .iter()
            .any(|text| text.contains("Update with npm i -g @ada-example/maps and restart")),
        "the code drew apart from its words: {shown:?}"
    );
}

/// A card that the chat draws is the same card in an open notice, and its address
/// can be followed from there.
#[test]
fn an_open_said_notice_draws_a_link_as_its_card() {
    let mut rt = prepared();
    rt.update(|s, _| {
        let agent = s.model.agents[1].id.clone();
        let said = said_notice(4, s.model.now, &agent, scenes::SAID_CARD);
        hold(s, vec![said], Vec::new(), None);
    });
    open(&mut rt);
    settle(&mut rt, 4);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert!(panel(&rt).open.contains(&4));
    settle(&mut rt, 4);
    let elements = rt.elements();
    let words = |text: &str| {
        let shown = (elements.iter()).filter(|e| !e.exiting && !e.path.contains("-natural"));
        shown
            .filter(|e| e.text.as_deref().is_some_and(|it| it.contains(text)))
            .count()
    };
    assert_eq!(words("<LinkCard"), 0, "the tag itself is drawn");
    assert_eq!(words("Maps 2.14.0 on the web"), 1);
    let card = (elements.iter())
        .find(|e| e.role == "link" && e.focusable)
        .expect("the card is a link");
    let label = card.label.as_deref().unwrap_or_default();
    assert!(label.contains("https://example.com/maps"), "{label}");
}

/// A long said message: paragraphs, a list and code, whose Markdown runs past
/// the closed row's three lines.
const SAID_LONG: &str = "Good morning. Here’s what happened overnight; nothing broke.\n\nAdded to the order page (tests pass): the fix so a cake without a message keeps its price, and `kitchen-box` reads its hours again.\n\n- lake: until tonight\n- ridge: until Tuesday\n\nNothing needs you.";

/// A window whose Notices panel holds one long said notice (4), opened.
fn long_said_window() -> Runtime<App> {
    let mut rt = prepared();
    rt.update(|s, _| {
        let agent = s.model.agents[1].id.clone();
        let mut said = said_notice(4, s.model.now, &agent, SAID_LONG);
        said.title = SAID_LONG.chars().take(80).collect();
        hold(s, vec![said], Vec::new(), None);
    });
    open(&mut rt);
    settle(&mut rt, 4);
    rt
}

/// A closed row never slices a line of a long said message: it shows the
/// words as one plain paragraph cut after three whole lines, and only an
/// opened row draws the Markdown.
#[test]
fn a_long_said_notice_is_cut_after_whole_lines_and_opens_as_markdown() {
    let mut rt = long_said_window();
    let body = rect_of(&rt, "notice-4-body").expect("the closed row shows its body");
    let whole = rt
        .state
        .windows
        .first()
        .notices_panel
        .open
        .as_ref()
        .unwrap()
        .body_heights[&4];
    assert!(
        (body[3] - 3. * TITLE_LINE).abs() < 0.5,
        "the closed body is {} tall, not three whole lines",
        body[3]
    );
    assert!(whole > body[3], "the whole body measured {whole}");
    let preview = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("notice-4-body"))
        .and_then(|e| e.text)
        .expect("the closed body is one paragraph of words");
    assert!(
        preview.starts_with("Good morning. Here’s what happened overnight; nothing broke. Added"),
        "{preview}"
    );
    assert!(
        rect_of(&rt, "notice-4-more").is_some(),
        "a cut body offers Show all"
    );
    hit(&mut rt, "notice-4-more");
    settle(&mut rt, 4);
    let opened = rect_of(&rt, "notice-4-body").unwrap();
    assert!(
        (opened[3] - whole).abs() < 0.5,
        "the opened body is {} tall, its Markdown {whole}",
        opened[3]
    );
    assert!(
        rt.elements()
            .into_iter()
            .all(|e| e.exiting || !e.path.contains("notice-4-body-natural")),
        "an opened body still lays out an unseen copy"
    );
}

/// A said list whose Markdown runs past three lines but whose words fit in
/// one plain line: the closed row shows every word and offers no Show all;
/// opening the row draws the list.
#[test]
fn a_said_preview_that_holds_every_word_offers_no_show_all() {
    let mut rt = prepared();
    let list = "Three walks:\n- lake: tonight\n- ridge: Tue\n- dunes: Thu";
    rt.update(|s, _| {
        let agent = s.model.agents[1].id.clone();
        let mut said = said_notice(4, s.model.now, &agent, list);
        said.title = "Three walks: - lake: tonight - ridge: Tue - dunes: Thu".into();
        hold(s, vec![said], Vec::new(), None);
    });
    open(&mut rt);
    settle(&mut rt, 4);
    let body = rect_of(&rt, "notice-4-body").unwrap();
    assert!(
        (body[3] - TITLE_LINE).abs() < 0.5,
        "the preview is {} tall, not one line",
        body[3]
    );
    assert!(
        rect_of(&rt, "notice-4-more").is_none(),
        "a preview that holds every word offers Show all"
    );
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 4);
    assert!(panel(&rt).open.contains(&4));
    assert!(rect_of(&rt, "notice-4-body").unwrap()[3] > 3. * TITLE_LINE);
    assert!(top_of(&rt, "Show less").is_some());
}

/// Show all stands right under the words it opens, and the row's actions on
/// its first line.
#[test]
fn show_all_stands_under_the_words_and_the_actions_over_them() {
    let mut rt = long_said_window();
    press(&mut rt, Key::Down);
    assert_eq!(panel(&rt).cursor, Some(4));
    let more = rect_of(&rt, "notice-4-more").expect("Show all");
    let body = rect_of(&rt, "notice-4-body").expect("the body");
    let dismiss = rect_of(&rt, "notice-4-Dismiss").expect("the reached row's actions");
    assert!((more[0] - body[0]).abs() <= 0.5, "{more:?} under {body:?}");
    assert!(more[1] >= body[1] + body[3]);
    assert!(
        dismiss[1] + dismiss[3] <= body[1] + 0.5,
        "{dismiss:?} {body:?}"
    );
}

/// Reaches notice `id` as the keys would, bringing its row into the list's
/// sight so a pointer can press its actions.
fn reach(rt: &mut Runtime<App>, id: u64) {
    rt.update(move |s, tx| {
        s.windows
            .first_mut()
            .notices_panel
            .open
            .as_mut()
            .unwrap()
            .panel
            .cursor = Some(id);
        tx.scroll_into_view_in(LIST, row_key(id));
    });
    settle(rt, 2);
}

mod chat_reveal;
