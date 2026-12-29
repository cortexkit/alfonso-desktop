//! A table that is too wide for its words, pressed and turned as a person does it, in
//! each place that draws Markdown.

use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime, WheelEvent};

use super::LABEL;
use super::scenes::{WIDE, answer, chat, document, question, room, words};
use crate::screen_tests::{click, keyboard_at, press_key, settle, window_of};
use crate::state::App;

/// The last column of the table, by the words at its head.
const LAST: &str = "Rating";

/// The one table in the window that scrolls.
fn table(rt: &Runtime<App>) -> Option<ElementInfo> {
    let mut elements = rt.elements().into_iter();
    elements.find(|one| !one.exiting && one.label.as_deref() == Some(LABEL))
}

fn head(rt: &Runtime<App>, words: &str) -> ElementInfo {
    let mut elements = rt.elements().into_iter();
    let found = elements.find(|one| {
        let text = one.text.as_deref().unwrap_or_default();
        !one.exiting && text.trim_matches(['\u{2066}', '\u{2069}']) == words
    });
    found.unwrap_or_else(|| panic!("{words} is drawn"))
}

/// Whether all of the column headed `words` can be read.
fn is_in_sight(rt: &Runtime<App>, words: &str) -> bool {
    let [left, _, width, _] = table(rt).expect("the table scrolls").rect;
    let [x, _, w, _] = head(rt, words).rect;
    x >= left - 0.5 && x + w <= left + width + 0.5
}

fn thumb(rt: &Runtime<App>) -> [f32; 4] {
    let table = table(rt).expect("the table scrolls");
    let area = table
        .path
        .rsplit_once('/')
        .expect("it stands in the area")
        .0;
    let mut elements = rt.elements().into_iter();
    let bar = elements.find(|one| {
        !one.exiting && one.key.as_deref() == Some("thumb") && one.path.starts_with(area)
    });
    bar.expect("the bar is drawn").rect
}

fn turns(rt: &mut Runtime<App>, dx: f32, dy: f32, mods: Mods) {
    let [x, y, w, _] = table(rt).expect("the table scrolls").rect;
    // Over the head: the lower rows can be under the message box.
    let mut turn = WheelEvent::new(dx, dy).at(x + w / 2., y + 20.);
    // Shift turns an ordinary wheel horizontally. A precise vertical event
    // with Shift on macOS is a trackpad gesture that remains vertical.
    (turn.mods, turn.precise) = (mods, !mods.shift);
    rt.wheel_event(turn);
    settle(rt, 4);
}

const SHIFT: Mods = Mods {
    shift: true,
    alt: false,
    cmd: false,
    ctrl: false,
    logo: false,
};

type Place = (&'static str, fn(&mut App, &str));

const PLACES: [Place; 5] = [
    ("a chat", |s, words| {
        chat(s, words);
    }),
    ("a room", room),
    ("a question", question),
    ("an answer in a question's thread", answer),
    ("a document", document),
];

fn window(place: Place, columns: usize) -> Runtime<App> {
    let mut rt = window_of((900., 820.));
    rt.update(|s, _| (place.1)(s, &words(columns)));
    settle(&mut rt, 10);
    // A room folds a long post.
    let fold = rt.elements().into_iter().find(|one| {
        let key = one.key.as_deref().unwrap_or_default();
        key.starts_with("room-fold-") && !one.exiting
    });
    if let Some(fold) = fold {
        click(&mut rt, fold.rect);
        settle(&mut rt, 10);
    }
    rt
}

#[test]
fn a_wide_table_scrolls_inside_its_words_wherever_they_are_drawn() {
    for place in PLACES {
        let what = place.0;
        let mut rt = window(place, WIDE);
        let found = table(&rt).unwrap_or_else(|| panic!("no table scrolls in {what}"));
        // Its room is that of the words beside it, and the window never grows.
        let [x, y, w, h] = found.rect;
        assert!(x >= 0. && x + w <= 900., "{what}: {:?}", found.rect);
        assert!(is_in_sight(&rt, "Provider"), "{what}");
        assert!(!is_in_sight(&rt, LAST), "{what}: nothing is hidden");
        // The bar says so before anybody touches anything, under the rows.
        let bar = thumb(&rt);
        assert!(bar[2] > 20. && bar[2] < w, "{what}: {bar:?} for {w}");
        let last_row = head(&rt, "Tailspin").rect;
        assert!(
            bar[1] >= last_row[1] + last_row[3],
            "{what}: over the words"
        );
        assert!(bar[1] + bar[3] <= y + h + 0.5, "{what}");

        turns(&mut rt, -4_000., 0., Mods::default());
        assert!(is_in_sight(&rt, LAST), "{what}: the wheel sideways");
        assert!(!is_in_sight(&rt, "Provider"), "{what}");
        assert_eq!(table(&rt).unwrap().rect, found.rect, "{what}: it stays");
        turns(&mut rt, 4_000., 0., Mods::default());
        assert!(is_in_sight(&rt, "Provider"), "{what}: and back");
    }
}

/// The parts right inside `node` that a screen reader is told of.
fn parts(node: &serde_json::Value) -> &[serde_json::Value] {
    node["children"].as_array().map_or(&[], Vec::as_slice)
}

fn spoken<'a>(node: &'a serde_json::Value, role: &str) -> Option<&'a serde_json::Value> {
    if node["role"] == role {
        return Some(node);
    }
    parts(node).iter().find_map(|part| spoken(part, role))
}

#[test]
fn a_screen_reader_finds_the_rows_in_a_table_that_scrolls_and_in_one_that_fits() {
    for place in PLACES {
        let what = place.0;
        let rows_in = |node: &serde_json::Value| {
            let roles = parts(node).iter().map(|part| part["role"].clone());
            assert_eq!(roles.collect::<Vec<_>>(), ["row"; 5], "{what}: {node}");
        };
        let tree = window(place, WIDE).accessibility_json();
        let table = spoken(&tree, "table").expect(what);
        let [rows] = parts(table) else {
            panic!("{what}: {table}");
        };
        assert_eq!(rows["role"], "row-group", "{what}: {rows}");
        rows_in(rows);

        let tree = window(place, 3).accessibility_json();
        rows_in(spoken(&tree, "table").expect(what));
    }
}

#[test]
fn shift_with_the_wheel_and_a_drag_of_the_bar_move_a_table() {
    let mut rt = window(PLACES[0], WIDE);
    turns(&mut rt, 0., -4_000., SHIFT);
    assert!(is_in_sight(&rt, LAST), "Shift and the wheel");
    turns(&mut rt, 0., 4_000., SHIFT);
    assert!(is_in_sight(&rt, "Provider"));

    let [x, y, w, h] = thumb(&rt);
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    settle(&mut rt, 2);
    rt.pointer_down(x, y);
    for step in 1..=10 {
        rt.pointer_move(x + step as f32 * 60., y);
        rt.frame(1. / 60.);
    }
    rt.pointer_up(x + 600., y);
    settle(&mut rt, 4);
    assert!(is_in_sight(&rt, LAST), "a drag of the bar");
}

/// The wheel turned the usual way goes on moving the chat, with the pointer over the
/// table.
#[test]
fn the_wheel_moves_the_chat_and_not_the_table_under_the_pointer() {
    let mut rt = window_of((900., 420.));
    let long = format!("{}\n\n{}", words(WIDE), "More of it.\n\n".repeat(30));
    rt.update(|s, tx| {
        let agent = chat(s, &long);
        let area = crate::chat::subject::Subject::Alfonso(agent).viewport(2);
        s.draw_chat_lists();
        tx.scroll_to_y(area, 0.);
    });
    settle(&mut rt, 10);
    let (before, provider) = (table(&rt).unwrap().rect, head(&rt, "Provider").rect[0]);
    turns(&mut rt, 0., -80., Mods::default());
    let after = table(&rt).unwrap().rect;
    assert!(
        (before[1] - after[1] - 80.).abs() < 1.,
        "{before:?} {after:?}"
    );
    assert_eq!(head(&rt, "Provider").rect[0], provider);
}

#[test]
fn the_keyboard_reaches_a_table_that_scrolls_and_moves_it() {
    for place in PLACES {
        let what = place.0;
        let mut rt = window(place, WIDE);
        let is_focused = |rt: &Runtime<App>| table(rt).is_some_and(|table| table.focused);
        for _ in 0..60 {
            if is_focused(&rt) {
                break;
            }
            press_key(&mut rt, Key::Tab);
            settle(&mut rt, 2);
        }
        assert!(is_focused(&rt), "{what}: Tab never reaches the table");
        assert!(table(&rt).unwrap().focus_visible, "{what}: with a ring");
        let start = head(&rt, "Provider").rect[0];
        let presses = |rt: &mut Runtime<App>, key: Key| {
            press_key(rt, key);
            settle(rt, 30);
        };
        presses(&mut rt, Key::Right);
        let moved = head(&rt, "Provider").rect[0];
        assert!(moved < start - 10., "{what}: Right");
        presses(&mut rt, Key::Left);
        assert_eq!(head(&rt, "Provider").rect[0], start, "{what}: Left");
        presses(&mut rt, Key::End);
        assert!(is_in_sight(&rt, LAST), "{what}: End");
        presses(&mut rt, Key::Home);
        assert_eq!(head(&rt, "Provider").rect[0], start, "{what}: Home");
        assert!(is_focused(&rt), "{what}");
    }
}

/// The panes stay in reach of Tab, and a table that fits is passed over. What Tab
/// reaches shows its ring, also when a click had put the ring out before.
#[test]
fn tab_goes_from_a_pane_to_its_wide_table_and_on_to_the_next_pane() {
    let mut rt = window_of((1280., 820.));
    rt.update(|s, _| {
        chat(s, &words(WIDE));
        crate::chat::scenes::pane_at(s, 500.);
    });
    settle(&mut rt, 10);
    let panes = rt.state.shown_panes(crate::state::FIRST);
    let [one, other] = [0, 1].map(|at| crate::holder::pane_key(panes[at].0));
    rt.update(|_, tx| tx.focus(one.clone(), false));
    settle(&mut rt, 2);
    let tabs = |rt: &mut Runtime<App>, shift: bool| {
        let mods = Mods {
            shift,
            ..Mods::default()
        };
        let key = Key::Tab;
        rt.key(KeyEvent { key, mods });
        settle(rt, 2);
        let at = keyboard_at(rt);
        let mut drawn = rt.elements().into_iter().filter(|one| !one.exiting);
        let rings = drawn.any(|one| one.focused && one.focus_visible);
        assert!(rings, "{at:?} has the keyboard and no ring");
        // As after a click: the next step has to light it again.
        rt.update(|_, tx| {
            let at = tx.focused().map(str::to_owned);
            tx.focus(at.expect("something has the keyboard"), false);
        });
        settle(rt, 2);
        at
    };
    let table = table(&rt).and_then(|table| table.key);
    assert!(table.is_some());
    assert_eq!(tabs(&mut rt, false), table);
    assert_eq!(tabs(&mut rt, false), Some(other.clone()));
    assert_eq!(tabs(&mut rt, true), Some(one.clone()));
    assert_eq!(tabs(&mut rt, false), table);
    assert_eq!(tabs(&mut rt, true), Some(one.clone()), "back to the pane");

    rt.update(|s, _| {
        chat(s, &words(3));
        crate::chat::scenes::pane_at(s, 500.);
    });
    settle(&mut rt, 10);
    let panes = rt.state.shown_panes(crate::state::FIRST);
    let [one, other] = [0, 1].map(|at| crate::holder::pane_key(panes[at].0));
    rt.update(|_, tx| tx.focus(one, false));
    settle(&mut rt, 2);
    assert_eq!(tabs(&mut rt, false), Some(other));
}

/// A table that fits is no stop of the keyboard, and has no bar and no room for one.
#[test]
fn a_table_that_fits_is_as_before() {
    for place in PLACES {
        let rt = window(place, 3);
        assert!(table(&rt).is_none(), "{}", place.0);
        let last = head(&rt, "Tailspin").rect;
        let after = head(&rt, "The last column is what I would go by.").rect;
        assert!(after[1] > last[1] + last[3], "{}", place.0);
    }
}

/// The window is made wide enough for all columns, and narrow again.
#[test]
fn a_table_follows_the_room_that_its_words_have() {
    for place in PLACES {
        let what = place.0;
        let mut rt = window(place, 6);
        rt.set_viewport((480., 820.), 1.);
        settle(&mut rt, 10);
        assert!(table(&rt).is_some(), "{what}: narrow");
        rt.set_viewport((1700., 820.), 1.);
        settle(&mut rt, 10);
        assert!(table(&rt).is_none(), "{what}: wide");
        rt.set_viewport((480., 820.), 1.);
        settle(&mut rt, 10);
        assert!(table(&rt).is_some(), "{what}: narrow again");
    }
}

/// A drag over the words takes those of several rows and columns.
#[test]
fn the_text_of_a_table_that_scrolls_can_be_selected_and_copied() {
    let mut rt = window(PLACES[0], WIDE);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    turns(&mut rt, -4_000., 0., Mods::default());
    let middle = |rect: [f32; 4]| rect[1] + rect[3] / 2.;
    let (from, to) = (head(&rt, "Finland").rect, head(&rt, "Netherlands").rect);
    let start = [from[0] + 1., middle(from)];
    let end = [to[0] + to[2] - 1., middle(to)];
    rt.pointer_move(start[0], start[1]);
    rt.pointer_down(start[0], start[1]);
    for step in 1..=6 {
        let part = step as f32 / 6.;
        let at = |axis: usize| start[axis] + (end[axis] - start[axis]) * part;
        rt.pointer_move(at(0), at(1));
        rt.frame(1. / 60.);
    }
    rt.pointer_up(end[0], end[1]);
    settle(&mut rt, 2);
    rt.key(KeyEvent {
        key: Key::Command('c'),
        mods: Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..Mods::default()
        },
    });
    rt.frame(0.);
    let copied = clipboard.content().expect("something was copied");
    let copied = copied.text();
    let holds = |words: &str| copied.contains(words);
    assert!(
        holds("Finland") && holds("avoid") && holds("Netherlands"),
        "{copied}"
    );
}

/// A press on a table's words leaves the keyboard where a press beside it does.
#[test]
fn a_press_on_a_table_keeps_the_keyboard_in_the_pane() {
    let mut rt = window(PLACES[0], WIDE);
    let at = head(&rt, "Fabrikam").rect;
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert!(!table(&rt).unwrap().focused);
    let pane = crate::holder::pane_key(2);
    let mut elements = rt.elements().into_iter();
    assert!(elements.any(|one| one.focused && one.key.as_deref() == Some(&*pane)));
}
