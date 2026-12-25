//! A quick session's window at three window sizes, measured in each state the
//! session can stand in: its panes fill the room beside the rail, with no gap, no
//! empty column and nothing of the page behind them; each draws something, inside
//! its own edges; no word of the Chat is cut but the session's name; and a turn
//! that runs is said once, with one Stop.

use alfonso_core::views::Component;
use alfonso_core::voice::MICROPHONE;

use super::quick_chat::{chat_page, contested, dictation, show_open_code};
use super::quick_personas::SIZES;
use super::*;
use crate::chat::quick::{ALERT, IDENTITY, LAST_KNOWN};
use crate::screen_tests::sessions_rail::chat::readers::{arrange, every_reader, pane_of, serve};
use crate::screen_tests::sessions_rail::chat::{
    drawn_text, identity, pane, prompt, proof, until_drawn, visit,
};
use crate::source::quick_sessions::area;
use crate::state::FIRST;

fn right(r: [f32; 4]) -> f32 {
    r[0] + r[2]
}

fn bottom(r: [f32; 4]) -> f32 {
    r[1] + r[3]
}

/// Whether `inner` lies in `outer`, give or take the half point a length is
/// rounded by.
fn within(inner: [f32; 4], outer: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && right(inner) <= right(outer) + 0.5
        && bottom(inner) <= bottom(outer) + 0.5
}

/// The width and height two places share.
fn shared(a: [f32; 4], b: [f32; 4]) -> [f32; 2] {
    [
        right(a).min(right(b)) - a[0].max(b[0]),
        bottom(a).min(bottom(b)) - a[1].max(b[1]),
    ]
}

/// What is wrong with how window 1's panes fill its room.
fn gaps(rt: &Runtime<App>, elements: &[ElementInfo]) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut room = rect_of(rt, "view").expect("the room beside the rail");
    room[2] -= crate::shell::VIEW_INSET;
    let status = rect_of(rt, "status").expect("the status bar");
    if bottom(room) > status[1] + 0.5 {
        wrong.push(format!("the room {room:?} runs under the bar {status:?}"));
    }
    let drawn: Vec<(&str, [f32; 4])> = elements
        .iter()
        .filter_map(|e| Some((e.key.as_deref()?.strip_prefix("pane-inset-")?, e.rect)))
        .collect();
    let own: Vec<String> = visit(rt)
        .tree()
        .panes()
        .into_iter()
        .map(|(pane, _)| pane.to_string())
        .collect();
    if drawn.iter().map(|(pane, _)| *pane).ne(own.iter()) {
        wrong.push(format!("the panes {drawn:?}, not the session's {own:?}"));
    }
    let mut filled = 0.;
    for (at, (pane, rect)) in drawn.iter().enumerate() {
        filled += rect[2] * rect[3];
        if !within(*rect, room) {
            wrong.push(format!("pane {pane} at {rect:?} leaves the room {room:?}"));
        }
        for (other, beside) in &drawn[at + 1..] {
            let [w, h] = shared(*rect, *beside);
            if w > 0.5 && h > 0.5 {
                wrong.push(format!("panes {pane} and {other} share {w} by {h}"));
            }
        }
    }
    // Panes that lie in the room and share none of it fill it exactly when
    // their areas add up to it. A column a point wide would show.
    if (filled - room[2] * room[3]).abs() > room[3] {
        wrong.push(format!("the panes fill {filled} of {room:?}: {drawn:?}"));
    }
    wrong
}

/// What is wrong with what pane `pane` draws. Only a list's rows may stand
/// partly out of sight, at its top or bottom.
fn cuts(rt: &Runtime<App>, elements: &[ElementInfo], pane: u64) -> Vec<String> {
    let mut wrong = Vec::new();
    let key = crate::holder::pane_key(pane);
    let sheet = element(rt, &key).unwrap_or_else(|| panic!("{key} drawn"));
    let inside = format!("{}/", sheet.path);
    let own: Vec<&ElementInfo> = elements
        .iter()
        .filter(|e| e.path.starts_with(&inside))
        .collect();
    let says = |e: &&&ElementInfo| e.text.as_deref().is_some_and(|text| !text.is_empty());
    if !own
        .iter()
        .filter(says)
        .any(|e| e.visible[2] > 1. && e.visible[3] > 1.)
    {
        wrong.push(format!("{key} says nothing"));
    }
    let scrolls: Vec<String> = own
        .iter()
        .filter(|e| e.scroll_axes != [false, false])
        .map(|e| format!("{}/", e.path))
        .collect();
    let chats = visit(rt).shows(pane, Component::Chat);
    for e in own.iter().filter(|e| says(e) || e.focusable) {
        let what = || format!("{key}: {:?} {:?} {:?}", e.key, e.text, e.rect);
        let named = e.path.contains(&format!("/{IDENTITY}"));
        let scrolled = scrolls.iter().any(|path| e.path.starts_with(path));
        let clipped = [0, 1].map(|axis| {
            let gone = [
                e.visible[axis] - e.rect[axis],
                e.rect[axis + 2] - e.visible[axis + 2],
            ];
            gone.iter().any(|gone| *gone > 0.5)
        });
        if e.rect[0] < sheet.rect[0] - 0.5 || right(e.rect) > right(sheet.rect) + 0.5 {
            wrong.push(format!("{} leaves its pane", what()));
        }
        if !named && (clipped[0] || (clipped[1] && !scrolled)) {
            wrong.push(format!("{} is clipped to {:?}", what(), e.visible));
        }
        // A long word in a list's row or a reader's gives way where the row
        // says so. In the Chat's header and message box none may.
        if e.text_cut && !named && !(e.truncate && (scrolled || !chats)) {
            wrong.push(format!("{} is cut", what()));
        }
    }
    wrong
}

/// Checks window 1's session as it is drawn now, in state `state`: a turn
/// runs when `running`, and the box offers the microphone when `microphone`.
#[track_caller]
fn check(rig: &mut Rig, state: &str, running: bool, microphone: bool) {
    rig.rt.pointer_leave();
    rig.frames(4);
    let rt = &rig.rt;
    let elements: Vec<ElementInfo> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    let mut wrong = gaps(rt, &elements);
    for (pane, _) in visit(rt).tree().panes() {
        wrong.extend(cuts(rt, &elements, pane));
    }
    let count = |what: &str| {
        let said = |e: &&ElementInfo| {
            let text = e.text.as_deref().unwrap_or_default();
            text == what || e.label.as_deref() == Some(what)
        };
        elements.iter().filter(said).count()
    };
    let chat = pane(rt);
    if visit(rt).tree().panes().contains(&(chat, Component::Chat)) {
        let stop = alfonso_core::wire::stop::StopControl::Ready.label();
        for (what, times) in [
            ("Working", usize::from(running)),
            (stop, usize::from(running)),
            ("Send", usize::from(!running)),
            (MICROPHONE, usize::from(microphone)),
        ] {
            if count(what) != times {
                wrong.push(format!("{what:?} is there {} times", count(what)));
            }
        }
        // The message box stands at the pane's foot, whole.
        let sheet = rect_of(rt, &crate::holder::pane_key(chat)).unwrap();
        let foot = rect_of(rt, &prompt(rt)).expect("the message box");
        let under = bottom(sheet) - bottom(foot);
        if !within(foot, sheet) || !(0. ..=16.).contains(&under) {
            wrong.push(format!("the message box {foot:?} in {sheet:?}"));
        }
    }
    assert!(wrong.is_empty(), "{state}:\n{}", wrong.join("\n"));
}

fn zoom(rig: &mut Rig, component: Component) {
    let pane = pane_of(&rig.rt, component);
    rig.rt.update(move |s, _| {
        let at = area::visit(s, FIRST).unwrap().at();
        assert!(area::toggle_zoom(s, FIRST, at, pane));
    });
    rig.frames(3);
}

/// At rest, with and without dictation, with its detail menu open, with the
/// context map in the Chat's place, over the app's default page and over one
/// with every pane a session can have, and zoomed to each of those.
#[test]
fn a_session_at_rest_fills_its_window_at_every_size() {
    for size in SIZES {
        chat_page(size, false, false, |rig, _, recorder| {
            let case = |state: &str| format!("{size:?}, {state}");
            check(rig, &case("Magic Context out of reach"), false, false);
            serve(recorder);
            zoom(rig, Component::Chat);
            check(rig, &case("the Chat alone"), false, false);
            zoom(rig, Component::Chat);
            until_drawn(rig, "/ 99k");
            check(rig, &case("at rest"), false, false);
            dictation(rig);
            check(rig, &case("dictation offered"), false, true);

            // In a pane as narrow as at 980 points only its key opens it.
            let chat = pane(&rig.rt);
            focus(&mut rig.rt, &crate::holder::pane_key(chat));
            press(&mut rig.rt, Key::Text("d".into()));
            check(rig, &case("the detail menu open"), false, true);
            let menu = element(&rig.rt, "chat-detail-panel").expect("the menu");
            let whole = [0., 0., size.0 as f32, size.1 as f32];
            assert!(within(menu.rect, whole), "{size:?}: {:?}", menu.rect);
            let inside = format!("{}/", menu.path);
            for e in rig.rt.elements() {
                if e.path.starts_with(&inside) && e.text.is_some() {
                    assert!(!e.text_cut, "{size:?}: {:?} is cut", e.text);
                    assert!(within(e.rect, menu.rect), "{size:?}: {e:?}");
                }
            }
            press(&mut rig.rt, Key::Escape);

            click_key(&mut rig.rt, &format!("tab-{chat}-context map"));
            rig.until("the map drawn", |rig| {
                element(&rig.rt, &format!("context-map-{chat}")).is_some()
            });
            check(rig, &case("the context map in its place"), false, false);
            click_key(&mut rig.rt, &format!("tab-{chat}-chat"));

            arrange(rig, every_reader());
            until_drawn(rig, "Reasoning");
            check(rig, &case("every pane"), false, true);
            for component in [Component::Context, Component::Breakdown, Component::StepLog] {
                zoom(rig, component);
                rig.settle();
                assert!(element(&rig.rt, IDENTITY).is_some());
                check(rig, &case(&format!("{component:?} alone")), false, false);
                zoom(rig, component);
            }
        });
    }
}

/// With a reply running, away from its computer, with its row no longer
/// proved, and with a Cache over the Chat.
#[test]
fn a_session_running_away_or_unproved_fills_its_window_at_every_size() {
    for size in SIZES {
        chat_page(size, false, true, |rig, _, recorder| {
            serve(recorder);
            check(rig, &format!("{size:?}, running"), true, false);
        });
        chat_page(size, false, false, |rig, _, _| {
            rig.link("fa", None);
            rig.until("the chat away", |rig| element(&rig.rt, ALERT).is_some());
            check(rig, &format!("{size:?}, away"), false, false);
        });
        chat_page(size, false, false, |rig, _, recorder| {
            contested(rig, recorder, (A, "Studio"));
            assert!(identity(&rig.rt).ends_with(LAST_KNOWN));
            assert!(drawn_text(&rig.rt, LAST_KNOWN));
            check(rig, &format!("{size:?}, last known"), false, false);
        });
        chat_page(size, false, false, |rig, _, recorder| {
            crate::screen_tests::sessions_rail::chat::cache::serve(recorder);
            show_open_code(rig, recorder);
            rig.until("the steps drawn", |rig| {
                let pane = pane_of(&rig.rt, Component::Cache);
                element(&rig.rt, &format!("cache-{pane}-strip")).is_some()
            });
            until_drawn(rig, "Reasoning");
            check(rig, &format!("{size:?}, with a Cache"), false, false);
        });
    }
}

/// The narrowest pane a Chat gets, 320 points wide, with a long title on a
/// computer of a long name and the row no longer proved.
#[test]
fn the_narrowest_last_known_chat_cuts_nothing_but_its_name() {
    let (mut rig, _) = proof::narrow();
    let sheet = rect_of(&rig.rt, &crate::holder::pane_key(pane(&rig.rt))).unwrap();
    assert!((sheet[2] - 320.).abs() < 2., "{sheet:?}");
    assert!(identity(&rig.rt).ends_with(LAST_KNOWN));
    check(&mut rig, "320 points", false, false);
}

/// Of the sessions listed only the one shown is read: no request about a
/// session goes out for another.
#[test]
fn only_the_session_shown_is_read_of_all_that_are_listed() {
    chat_page(SIZES[1], false, false, |rig, chat, recorder| {
        serve(recorder);
        arrange(rig, every_reader());
        // What was refused before is asked for again once back in sight.
        zoom(rig, Component::Chat);
        zoom(rig, Component::Chat);
        until_drawn(rig, "Reasoning");
        rig.settle();
        let asked = recorder.take_captured();
        let named: Vec<Value> = asked
            .iter()
            .map(|got| serde_json::from_slice::<Value>(&got.body).unwrap())
            .map(|body| body["params"]["session"].clone())
            .filter(|session| !session.is_null())
            .collect();
        assert!(named.len() > 3, "{named:?}");
        for session in named {
            let own = [&session, &session["session"]].contains(&&json!(chat.session()));
            assert!(own, "{session} was asked about");
        }
    });
}
