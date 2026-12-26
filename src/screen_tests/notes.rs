use std::{cell::RefCell, rc::Rc};

use alfonso_core::{gate::Gate, views::Component, wire::Op};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use crate::{
    dialog::Dialog,
    holder::pane_key,
    magic_context::notes::{
        dialog::{BODY, DELETE, DISMISS, SHOW, shown as note_dialog},
        head_key, preview,
    },
    source::magic_context as source,
    state::App,
};

use super::{
    click, rect_of,
    window_draws::{in_window, two_windows},
    window_of,
};

type Calls = Rc<RefCell<Vec<(Op, Value)>>>;

fn notes(count: u64) -> Value {
    json!({"result":{"schema":1,"op":"notes.page","as_of_ms": 50,
        "notes":(1..=count).map(|id| json!({
            "id":id,"content":format!("Note {id}\nIts full text can be read here."),
            "type":"session","status":"active","created_at":10,"updated_at":10 + id,
        })).collect::<Vec<_>>(), "next":null}})
}

fn window(before: Value, after: Option<Value>, hidden: bool) -> (Runtime<App>, Calls, u64) {
    let mut rt = window_of((1440., 900.));
    let calls = Calls::default();
    let out = calls.clone();
    rt.window_focus(true);
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let mut read = false;
        source::record_window(
            s,
            Box::new(move |op, params| {
                out.borrow_mut().push((op, params.clone()));
                if op == Op::McNotesPage {
                    let reply = if read {
                        after.as_ref().unwrap_or(&before)
                    } else {
                        &before
                    };
                    read = true;
                    Some(serde_json::to_vec(reply).unwrap())
                } else {
                    source::recorded_call(op, &params)
                }
            }),
        );
        source::notes_home(s, crate::state::FIRST);
        if hidden {
            s.show_view_keyed("Fleet");
        }
    });
    let pane = rt
        .state
        .views()
        .iter()
        .find(|view| view.id == "Focus")
        .unwrap()
        .root
        .panes()
        .into_iter()
        .find(|(_, kind)| *kind == Component::Notes)
        .unwrap()
        .0;
    (rt, calls, pane)
}

fn notes_windows(reply: impl Fn(&Value) -> Value + 'static) -> (Runtime<App>, String, Calls, u64) {
    let (mut rt, b) = two_windows();
    let calls = Calls::default();
    let out = calls.clone();
    let mut notes_pane = None;
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        source::record_window(
            s,
            Box::new(move |op, params| {
                out.borrow_mut().push((op, params.clone()));
                if op == Op::McNotesPage {
                    Some(serde_json::to_vec(&reply(&params)).unwrap())
                } else {
                    source::recorded_call(op, &params)
                }
            }),
        );
        notes_pane = Some(source::notes_home(s, crate::state::FIRST).0);
    });
    in_window(&mut rt, &b, |s, tx| {
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        s.open_view("Focus", tx);
    });
    (rt, b, calls, notes_pane.unwrap())
}

#[track_caller]
fn until(rt: &mut Runtime<App>, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..120 {
        if ready(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(ready(rt), "Notes did not reach the expected state");
}

fn key(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

fn tap(rt: &mut Runtime<App>, which: Key) {
    rt.key(key(which.clone()));
    rt.frame(0.);
    rt.key_up(key(which));
    rt.frame(0.);
}

fn focused(rt: &Runtime<App>, target: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.focused && e.key.as_deref() == Some(target))
}

/// Tabs from where the keyboard is to `target`: the dialog's head controls
/// come before its foot's buttons.
fn tab_to(rt: &mut Runtime<App>, target: &str) {
    for _ in 0..6 {
        if focused(rt, target) {
            return;
        }
        tap(rt, Key::Tab);
    }
    assert!(focused(rt, target), "Tab never reached {target}");
}

/// Whether the pane's head shows `count` as its number of notes.
fn count_shown(rt: &Runtime<App>, pane: u64, count: &str) -> bool {
    let Some([left, top, width, _]) = rect_of(rt, &pane_key(pane)) else {
        return false;
    };
    let rows = rect_of(rt, &format!("notes-{pane}")).map_or(top, |rect| rect[1]);
    rt.elements().iter().any(|e| {
        let [x, y, ..] = e.rect;
        !e.exiting
            && e.text.as_deref() == Some(count)
            && (left..left + width).contains(&x)
            && (top..rows).contains(&y)
    })
}

fn text(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// Whether any drawn text holds `words`, as a paragraph of Markdown does.
fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

/// The note the open dialog shows, if a note's dialog is open.
fn in_dialog(rt: &Runtime<App>) -> Option<u64> {
    match rt.state.windows.first().dialog.as_ref() {
        Some(Dialog::MagicNote(opened)) => Some(opened.id),
        _ => None,
    }
}

fn ready(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key) && e.focusable)
}

/// Reaches the row `steps` down with the arrow key, opens it with Return,
/// and waits for the dialog's Dismiss to be ready.
fn open_at(rt: &mut Runtime<App>, pane: u64, steps: usize, id: u64) {
    until(rt, |rt| {
        rect_of(rt, &format!("notes-{pane}-row-{id}")).is_some()
    });
    rt.update(move |_, tx| tx.focus(pane_key(pane), false));
    for _ in 0..steps {
        tap(rt, Key::Down);
    }
    tap(rt, Key::Enter);
    until(rt, |rt| in_dialog(rt) == Some(id) && ready(rt, DISMISS));
}

fn open(rt: &mut Runtime<App>, pane: u64) {
    open_at(rt, pane, 1, 2);
}

fn runs(calls: &Calls) -> Vec<Value> {
    calls
        .borrow()
        .iter()
        .filter(|(op, _)| *op == Op::OccipitalCommandsRun)
        .map(|(_, p)| p.clone())
        .collect()
}

fn reads(calls: &Calls) -> usize {
    calls
        .borrow()
        .iter()
        .filter(|(op, _)| *op == Op::McNotesPage)
        .count()
}

#[test]
fn notes_two_windows_read_and_show_their_own_alfonsos() {
    let (mut rt, b, calls, pane) = notes_windows(|params| {
        if params["project"] != "pj-other" {
            return notes(2);
        }
        if params["cursor"] == "older-notes" {
            let mut older = notes(1);
            older["result"]["notes"][0] = json!({
                "id": 51, "content": "An older note from the other Fonso", "type": "session",
                "status": "active", "created_at": 10, "updated_at": 10,
            });
            return older;
        }
        let mut first = notes(50);
        first["result"]["notes"][49]["content"] = "A note from the other Fonso".into();
        first["result"]["next"] = "older-notes".into();
        first
    });
    in_window(&mut rt, &b, |s, tx| {
        let agent = &mut s.model.agents[1];
        agent.project_id = Some("pj-other".into());
        let agent = agent.id.clone();
        source::notes_residence(s, &agent, "other-session");
        let group = s.view_of(tx.window_key()).root.groups()[0].0;
        assert!(s.pick_agent(tx.window_key(), group, &agent));
    });

    // The main window's poll must start both reads, even before B draws.
    until(&mut rt, |rt| text(rt, "Note 2"));
    assert!(!text(&rt, "A note from the other Fonso"));
    let initial: Vec<_> = calls
        .borrow()
        .iter()
        .filter(|(op, _)| *op == Op::McNotesPage)
        .map(|(_, params)| params.clone())
        .collect();
    assert_eq!(initial.len(), 2, "both homes must send one read each");
    assert_eq!(initial[1]["project"], "pj-other");
    assert_eq!(initial[1]["session"]["session"], "other-session");
    rt.with_window(&b, |rt| {
        until(rt, |rt| text(rt, "A note from the other Fonso"));
        assert!(rect_of(rt, &head_key(pane, 2)).is_none());
        assert_eq!(reads(&calls), 2, "older notes are not in sight yet");
        rt.update(move |_, tx| tx.scroll_to_y(format!("notes-{pane}"), 10_000.));
        until(rt, |rt| count_shown(rt, pane, "51"));
        rt.update(move |_, tx| tx.scroll_to_y(format!("notes-{pane}"), 10_000.));
        until(rt, |rt| text(rt, "An older note from the other Fonso"));
    })
    .unwrap();
    let mut next = initial[1].clone();
    next["cursor"] = "older-notes".into();
    assert_eq!(reads(&calls), 3);
    assert!(calls.borrow().contains(&(Op::McNotesPage, next)));
}

#[test]
fn notes_two_windows_keep_separate_row_selections() {
    let (mut rt, b, calls, pane) = notes_windows(|_| notes(3));
    until(&mut rt, |rt| text(rt, "Note 3"));
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    tap(&mut rt, Key::Down);
    tap(&mut rt, Key::Down);
    rt.with_window(&b, |rt| {
        until(rt, |rt| text(rt, "Note 3"));
        rt.update(|_, tx| tx.focus(pane_key(pane), false));
        tap(rt, Key::Down);
    })
    .unwrap();
    assert_eq!(reads(&calls), 1, "both windows show the same home");
    tap(&mut rt, Key::Enter);
    until(&mut rt, |rt| in_dialog(rt).is_some());
    assert_eq!(in_dialog(&rt), Some(2), "B's arrow must not move A's pick");
    rt.with_window(&b, |rt| {
        tap(rt, Key::Enter);
        let opened =
            |rt: &Runtime<App>| note_dialog(&rt.state, Some(b.as_str())).map(|note| note.id);
        until(rt, |rt| opened(rt).is_some() && ready(rt, DISMISS));
        assert_eq!(opened(rt), Some(3));
    })
    .unwrap();
}

#[test]
fn notes_shows_reading_while_first_answer_is_held() {
    let (mut rt, calls, pane) = window(notes(0), None, false);
    rt.update(|s, _| source::hold_answers(s, |op, _| op == Op::McNotesPage));
    until(&mut rt, |rt| {
        reads(&calls) == 1 && rect_of(rt, &pane_key(pane)).is_some()
    });
    let [left, top, width, height] = rect_of(&rt, &pane_key(pane)).unwrap();
    assert!(
        rt.elements().iter().any(|e| {
            let [x, y, ..] = e.rect;
            !e.exiting
                && e.text.as_deref() == Some("Reading…")
                && (left..left + width).contains(&x)
                && (top..top + height).contains(&y)
        }),
        "the Notes pane says Reading… until its first answer"
    );
    assert!(!text(&rt, "No notes yet"));
    rt.update(|s, _| source::release_held(s));
    until(&mut rt, |rt| text(rt, "No notes yet"));
    assert!(!text(&rt, "Reading…"));
}

/// Where the keyboard lands when a note opens from its row: on the dialog's
/// surface, which takes its arrow keys while its buttons get ready.
#[test]
fn note_opening_focus() {
    let (mut rt, _, pane) = window(notes(2), None, false);
    until(&mut rt, |rt| text(rt, "Note 2"));
    open(&mut rt, pane);
    assert!(focused(&rt, crate::dialog::SURFACE));
}

/// Going back to a note reopens its dialog on the note the arrows moved to.
#[test]
fn back_reopens_the_note_the_arrows_moved_to() {
    let (mut rt, _, pane) = window(notes(2), None, false);
    until(&mut rt, |rt| text(rt, "Note 2"));
    open(&mut rt, pane);
    tap(&mut rt, Key::Down);
    until(&mut rt, |rt| in_dialog(rt) == Some(1));
    tap(&mut rt, Key::Escape);
    until(&mut rt, |rt| in_dialog(rt).is_none());
    super::go_in_history(&mut rt, false);
    until(&mut rt, |rt| in_dialog(rt) == Some(1));
}

#[test]
fn notes_return_opens_the_newest_note_whole_in_a_dialog_with_two_tab_reachable_buttons() {
    let (mut rt, _, pane) = window(notes(2), None, false);
    until(&mut rt, |rt| text(rt, "Note 2"));
    assert!(
        !shows(&rt, "Its full text can be read here."),
        "a row shows only its note's first line"
    );
    open(&mut rt, pane);
    let first = rect_of(&rt, &format!("notes-{pane}-row-2")).unwrap();
    let second = rect_of(&rt, &format!("notes-{pane}-row-1")).unwrap();
    assert!(first[1] < second[1]);
    assert!(shows(&rt, "Its full text can be read here."));
    let [x, y, w, h] = rect_of(&rt, BODY).unwrap();
    let in_body = |e: &&rune::ElementInfo| {
        let [ex, ey, ..] = e.rect;
        (x..x + w).contains(&ex) && (y..y + h).contains(&ey)
    };
    assert!(
        rt.elements()
            .iter()
            .filter(in_body)
            .all(|e| !e.text.as_deref().is_some_and(|t| t.contains("Note 2"))),
        "the head shows the title, so the body starts after it"
    );
    assert!(count_shown(&rt, pane, "2"));
    tab_to(&mut rt, DISMISS);
    tap(&mut rt, Key::Tab);
    assert!(focused(&rt, DELETE));
    tap(&mut rt, Key::Escape);
    until(&mut rt, |rt| {
        in_dialog(rt).is_none() && !shows(rt, "Its full text can be read here.")
    });
}

#[test]
fn notes_click_on_a_row_opens_its_note_whole_in_a_dialog() {
    let (mut rt, _, pane) = window(notes(2), None, false);
    let row = head_key(pane, 1);
    until(&mut rt, |rt| rect_of(rt, &row).is_some());
    assert!(!shows(&rt, "Its full text can be read here."));
    let rect = rect_of(&rt, &row).unwrap();
    click(&mut rt, rect);
    until(&mut rt, |rt| {
        in_dialog(rt) == Some(1) && shows(rt, "Its full text can be read here.")
    });
}

#[test]
fn notes_return_opens_the_row_the_keyboard_reached() {
    let (mut rt, _, pane) = window(notes(3), None, false);
    open_at(&mut rt, pane, 2, 2);
}

#[test]
fn notes_arrows_in_the_dialog_step_through_the_notes_and_escape_returns_to_that_row() {
    let (mut rt, _, pane) = window(notes(3), None, false);
    open_at(&mut rt, pane, 1, 3);
    tap(&mut rt, Key::Up);
    assert_eq!(
        in_dialog(&rt),
        Some(3),
        "the newest note has none before it"
    );
    tap(&mut rt, Key::Down);
    until(&mut rt, |rt| in_dialog(rt) == Some(2));
    tap(&mut rt, Key::Down);
    until(&mut rt, |rt| in_dialog(rt) == Some(1));
    tap(&mut rt, Key::Up);
    until(&mut rt, |rt| in_dialog(rt) == Some(2));
    tap(&mut rt, Key::Escape);
    let row = head_key(pane, 2);
    until(&mut rt, |rt| in_dialog(rt).is_none() && focused(rt, &row));
}

#[test]
fn notes_preview_shows_a_resting_pointer_the_notes_first_words() {
    let (mut rt, _, pane) = window(notes(2), None, false);
    let row = head_key(pane, 2);
    until(&mut rt, |rt| rect_of(rt, &row).is_some());
    let [x, y, w, h] = rect_of(&rt, &row).unwrap();
    rt.pointer_move(x + w * 0.6, y + h / 2.);
    rt.frame(0.);
    assert!(rect_of(&rt, "notes-preview").is_none());
    until(&mut rt, |rt| rect_of(rt, "notes-preview").is_some());
    assert!(text(&rt, "Its full text can be read here."));
    assert!(text(&rt, preview::OPEN));
    assert!(text(&rt, "Session note · Active"));
    assert!(in_dialog(&rt).is_none());
    rt.pointer_move(1., 1.);
    until(&mut rt, |rt| rect_of(rt, "notes-preview").is_none());
}

#[test]
fn notes_dismiss_runs_once_for_the_open_id_and_refreshes() {
    let (mut rt, calls, pane) = window(notes(2), Some(notes(1)), false);
    open(&mut rt, pane);
    tab_to(&mut rt, DISMISS);
    tap(&mut rt, Key::Enter);
    until(&mut rt, |rt| count_shown(rt, pane, "1"));
    let runs = runs(&calls);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["id"], "note_dismiss");
    assert_eq!(runs[0]["args"], json!({"ids":"2"}));
    assert_eq!(runs[0]["subject"]["project_id"], "pj-atlas");
    assert_eq!(reads(&calls), 2);
    assert_eq!(
        in_dialog(&rt),
        Some(1),
        "the dialog goes on to the note that took the dismissed one's place"
    );
}

/// The answer to a Dismiss was lost. Its note sends the same request once
/// more; another note's Dismiss waits, says so, and leads there.
#[test]
fn a_lost_dismiss_goes_out_again_from_its_note_and_the_others_lead_to_it() {
    use alfonso_core::magic_context::dispatch::{EARLIER_CHANGE_WAITS, TRY_AGAIN};

    let (mut rt, calls, pane) = window(notes(2), None, false);
    let out = calls.clone();
    rt.update(move |s, _| {
        let mut lost = true;
        source::record_window(
            s,
            Box::new(move |op, params| {
                out.borrow_mut().push((op, params.clone()));
                match op {
                    Op::McNotesPage => Some(serde_json::to_vec(&notes(2)).unwrap()),
                    Op::OccipitalCommandsRun if std::mem::take(&mut lost) => {
                        let lost = json!({"code": "command_outcome_unknown", "message": "lost"});
                        Some(serde_json::to_vec(&lost).unwrap())
                    }
                    _ => source::recorded_call(op, &params),
                }
            }),
        );
        source::notes_home(s, crate::state::FIRST);
    });
    open(&mut rt, pane);
    tab_to(&mut rt, DISMISS);
    tap(&mut rt, Key::Enter);
    until(&mut rt, |rt| text(rt, TRY_AGAIN));
    tap(&mut rt, Key::Down);
    until(&mut rt, |rt| {
        in_dialog(rt) == Some(1) && text(rt, EARLIER_CHANGE_WAITS)
    });
    assert!(!ready(&rt, DISMISS) && !text(&rt, TRY_AGAIN));
    tab_to(&mut rt, SHOW);
    tap(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        in_dialog(rt) == Some(2) && text(rt, TRY_AGAIN)
    });
    assert_eq!(runs(&calls).len(), 1, "nothing goes out by itself");
    tab_to(&mut rt, DISMISS);
    tap(&mut rt, Key::Enter);
    until(&mut rt, |rt| !text(rt, TRY_AGAIN));
    let runs = runs(&calls);
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0], runs[1], "the very same request");
}

/// A title that wraps to a second line grows the dialog's head by that line,
/// so the title keeps the head's usual room above it instead of touching the
/// dialog's top edge.
#[test]
fn notes_dialog_head_grows_for_a_title_on_two_lines() {
    let long = "the planner can't show a night's second log entry from a shared page \
                (Mae report pm_0123456789abcdef)";
    let page = json!({"result":{"schema":1,"op":"notes.page","as_of_ms": 50,
        "notes":[{"id":1,"content":format!("{long}\nThe body."),
            "type":"session","status":"active","created_at":10,"updated_at":11}],
        "next":null}});
    let (mut rt, _, pane) = window(page, None, false);
    open_at(&mut rt, pane, 1, 1);
    let head = rect_of(&rt, crate::dialog::HEAD).unwrap();
    // The pane's row shows the same words on one line; the head's are the
    // ones inside the head.
    let title = rt
        .elements()
        .iter()
        .find(|e| {
            !e.exiting
                && e.text.as_deref() == Some(long)
                && (head[1]..head[1] + head[3]).contains(&e.rect[1])
        })
        .map(|e| e.rect)
        .unwrap();
    assert!(title[3] > 30., "the title takes two lines: {title:?}");
    assert!(head[3] >= 72., "the head grew by a line: {head:?}");
    assert!(
        title[1] - head[1] >= 9.,
        "the title keeps room above it: head {head:?}, title {title:?}"
    );
}

#[test]
fn notes_dialog_closes_to_the_pane_when_the_last_note_is_dismissed() {
    let (mut rt, calls, pane) = window(notes(1), Some(notes(0)), false);
    open_at(&mut rt, pane, 1, 1);
    tab_to(&mut rt, DISMISS);
    tap(&mut rt, Key::Enter);
    until(&mut rt, |rt| text(rt, "No notes yet"));
    assert_eq!(runs(&calls).len(), 1);
    until(&mut rt, |rt| {
        in_dialog(rt).is_none() && focused(rt, &pane_key(pane))
    });
}

#[test]
fn notes_dismiss_needs_the_input_gate() {
    let (mut rt, calls, pane) = window(notes(2), None, false);
    open(&mut rt, pane);
    tab_to(&mut rt, DISMISS);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    tap(&mut rt, Key::Enter);
    assert!(
        runs(&calls).is_empty(),
        "Dismiss sent a command in a look-only window"
    );
}

#[test]
fn notes_delete_waits_for_a_full_hold_and_runs_once_for_the_open_id() {
    let (mut rt, calls, pane) = window(notes(2), Some(notes(1)), false);
    open(&mut rt, pane);
    tab_to(&mut rt, DELETE);
    rt.key(key(Key::Enter));
    rt.frame(0.);
    assert!(rt.state.windows.first().holds.is_holding());
    for _ in 0..29 {
        rt.frame(0.05);
    }
    assert!(runs(&calls).is_empty(), "Delete ran before 1.5 seconds");
    until(&mut rt, |rt| count_shown(rt, pane, "1"));
    rt.key_up(key(Key::Enter));
    rt.frame(0.1);
    let runs = runs(&calls);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["id"], "note_delete");
    assert_eq!(runs[0]["args"], json!({"ids":"2"}));
}

#[test]
fn notes_sends_no_hidden_read_and_shows_empty_only_after_an_answer() {
    let (mut rt, calls, _) = window(notes(0), None, true);
    until(&mut rt, |rt| {
        rt.state.view_of(crate::state::FIRST).id == "Fleet"
    });
    rt.frame(0.1);
    assert_eq!(reads(&calls), 0);
    assert!(!text(&rt, "No notes yet"));
    rt.update(|s, _| s.show_view_keyed("Focus"));
    until(&mut rt, |rt| text(rt, "No notes yet"));
    assert_eq!(reads(&calls), 1);
}

#[test]
fn notes_unknown_project_is_empty_but_other_refusals_are_failures() {
    let words = |code| json!({"error":{"code":code,"message":"No session of this project has been set up with Magic Context"}});
    let (mut rt, _, _) = window(words("project_unknown"), None, false);
    until(&mut rt, |rt| {
        text(rt, "No notes yet") || text(rt, alfonso_core::magic_context::READ_FAILED)
    });
    assert!(
        text(&rt, "No notes yet"),
        "an unknown project should show No notes yet, not a read failure"
    );
    assert!(shows(&rt, "keeps for later show here."));

    let (mut rt, _, _) = window(words("store_unavailable"), None, false);
    until(&mut rt, |rt| {
        text(rt, alfonso_core::magic_context::READ_FAILED)
    });
    assert!(!text(&rt, "No notes yet"));
}

#[test]
fn notes_refused_refresh_keeps_the_last_good_rows_and_hides_module_words() {
    let refusal = json!({"error":{"code":"store_unavailable","message":"SQLITE_BUSY"}});
    let (mut rt, calls, pane) = window(notes(2), Some(refusal), false);
    until(&mut rt, |rt| text(rt, "Note 1"));
    let place = |rt: &Runtime<App>| rect_of(rt, &format!("notes-{pane}-row-1"));
    let before = place(&rt).expect("the note's row");
    open(&mut rt, pane);
    tab_to(&mut rt, DISMISS);
    tap(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        text(rt, alfonso_core::magic_context::READ_FAILED)
    });
    assert!(text(&rt, "Note 1"));
    assert_eq!(place(&rt), Some(before), "the notes moved");
    let line = rt.elements().into_iter().find(|e| {
        e.text.as_deref() == Some(alfonso_core::magic_context::READ_FAILED) && !e.exiting
    });
    let under = line.expect("the line of the failed read").rect[1];
    assert!(
        under >= before[1] + before[3],
        "the line stands over the notes"
    );
    assert!(!text(&rt, "SQLITE_BUSY"));
    assert_eq!(reads(&calls), 2);
}

#[test]
fn notes_large_list_in_focus_stays_within_the_mounted_element_budget() {
    let (mut rt, _, pane) = window(notes(500), None, false);
    until(&mut rt, |rt| {
        rect_of(rt, &format!("notes-{pane}-row-500")).is_some()
    });
    let rows = rt
        .elements()
        .iter()
        .filter(|e| {
            !e.exiting
                && e.key.as_ref().is_some_and(|k| {
                    k.starts_with(&format!("notes-{pane}-row-")) && !k.ends_with("-head")
                })
        })
        .count();
    assert!(
        rows > 0 && rows < 20,
        "Notes mounted {rows} rows out of 500"
    );
    assert!(
        rt.stats.layout_nodes < 3_000,
        "Focus mounted {} elements",
        rt.stats.layout_nodes
    );
}

#[test]
fn notes_fetches_the_next_cursor_only_when_older_rows_near_sight() {
    let mut first = notes(50);
    first["result"]["next"] = "older-notes".into();
    let mut older = notes(1);
    older["result"]["notes"][0]["id"] = 51.into();
    older["result"]["notes"][0]["updated_at"] = 10.into();
    let (mut rt, calls, pane) = window(first, Some(older), false);
    until(&mut rt, |rt| {
        rect_of(rt, &format!("notes-{pane}-row-50")).is_some()
    });
    assert_eq!(reads(&calls), 1);
    rt.update(move |_, tx| tx.scroll_to_y(format!("notes-{pane}"), 10_000.));
    until(&mut rt, |rt| count_shown(rt, pane, "51"));
    let calls = calls.borrow();
    let mut reads = calls
        .iter()
        .filter(|(op, _)| *op == Op::McNotesPage)
        .map(|(_, params)| params);
    let mut wanted = reads.next().unwrap().clone();
    wanted["cursor"] = "older-notes".into();
    assert_eq!(reads.next(), Some(&wanted));
    assert_eq!(reads.next(), None);
}
