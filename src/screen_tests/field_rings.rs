//! A field, a message box or a control drawn round its own box shows its
//! focus ring only when the keyboard brought focus there, as on macOS,
//! Windows and the web (`:focus-visible`): a click puts the caret in a field
//! and draws nothing round it, and a key that brings focus back draws the
//! ring. A field's ring is drawn by the box round it, which no element
//! reports as focused, so these read the window's pixels where the ring
//! would be, as the renderer draws them.

use rune::{ElementInfo, Key, Runtime};

use super::gpu::Pictures;
use super::{REVERSE_TAB, click, labelled, press_key, press_with, rect_of, settle, window_of};
use crate::state::App;

/// The pixels of `image`, `width` pixels wide, where a focus ring round
/// `rect` is drawn: from 2 points inside its edge, where a ring drawn inward
/// sits, to 4 outside it, past the widest ring drawn outward (2 points wide
/// and 1 or 2 out). The window is drawn at one pixel to the point.
pub(super) fn ring_band(image: &[u8], width: usize, [x, y, w, h]: [f32; 4]) -> Vec<u8> {
    let height = image.len() / 4 / width;
    let at = |v: f32, most: usize| (v.max(0.) as usize).min(most);
    let (left, right) = (at((x - 4.).floor(), width), at((x + w + 4.).ceil(), width));
    let (top, bottom) = (
        at((y - 4.).floor(), height),
        at((y + h + 4.).ceil(), height),
    );
    let inside_x = at((x + 2.).ceil(), width)..at((x + w - 2.).floor(), width);
    let inside_y = at((y + 2.).ceil(), height)..at((y + h - 2.).floor(), height);
    let mut band = Vec::new();
    for row in top..bottom {
        for column in left..right {
            if inside_x.contains(&column) && inside_y.contains(&row) {
                continue;
            }
            let start = (row * width + column) * 4;
            band.extend_from_slice(&image[start..start + 4]);
        }
    }
    band
}

/// Pictures of a window, cut to the band where a ring round one box is.
struct Rings {
    pictures: Pictures,
    width: usize,
}

impl Rings {
    fn new((width, height): (f32, f32)) -> Self {
        Self {
            pictures: Pictures::sized(width as u32, height as u32),
            width: width as usize,
        }
    }

    /// The ring band round `rect`, as the window draws it now.
    fn round(&mut self, rt: &mut Runtime<App>, rect: [f32; 4]) -> Vec<u8> {
        let image = self.pictures.capture(rt);
        ring_band(&image, self.width, rect)
    }
}

/// The element that holds the keyboard.
fn focused(rt: &Runtime<App>) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .expect("something holds the keyboard")
}

/// Whether `outer` holds all of `inner`.
fn holds(outer: [f32; 4], inner: [f32; 4]) -> bool {
    outer[0] <= inner[0] + 0.5
        && outer[1] <= inner[1] + 0.5
        && outer[0] + outer[2] >= inner[0] + inner[2] - 0.5
        && outer[1] + outer[3] >= inner[1] + inner[3] - 0.5
}

/// The box drawn round the field at `field`: the smallest element with a
/// border that holds it, the field itself when it has one. A field's ring
/// goes round that box.
fn box_of(rt: &Runtime<App>, field: [f32; 4]) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.border_color.is_some() && holds(e.rect, field))
        .map(|e| e.rect)
        .min_by(|a, b| (a[2] * a[3]).total_cmp(&(b[2] * b[3])))
        .expect("the field sits in a box")
}

/// The key of the first element drawn whose key starts with `prefix` and
/// ends with `suffix`.
fn key_between(rt: &Runtime<App>, prefix: &str, suffix: &str) -> String {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .find(|key| key.starts_with(prefix) && key.ends_with(suffix))
        .unwrap_or_else(|| panic!("nothing drawn is keyed {prefix}…{suffix}"))
}

/// Checks the control at `field`, which must not hold the keyboard yet:
/// with the pointer resting on it, a click gives it the keyboard and
/// changes nothing round its box, and then `by_keys`, which leaves it and
/// comes back by the keyboard, draws a ring round the box.
fn click_then_keys(
    rt: &mut Runtime<App>,
    rings: &mut Rings,
    field: [f32; 4],
    by_keys: impl FnOnce(&mut Runtime<App>),
) {
    let frame = box_of(rt, field);
    rt.pointer_move(field[0] + field[2] / 2., field[1] + field[3] / 2.);
    settle(rt, 2);
    assert!(
        !holds(frame, focused_rect(rt)),
        "the control held the keyboard before the click"
    );
    let rest = rings.round(rt, frame);
    click(rt, field);
    settle(rt, 2);
    let held = focused(rt);
    assert!(
        holds(frame, held.rect),
        "the click left the keyboard on {:?}",
        held.key
    );
    assert!(!held.focus_visible, "the click made focus visible");
    assert!(
        rest == rings.round(rt, frame),
        "the click drew a ring round {:?}",
        held.key
    );
    by_keys(rt);
    settle(rt, 2);
    let held = focused(rt);
    assert!(
        holds(frame, held.rect),
        "the keys left the keyboard on {:?}",
        held.key
    );
    assert!(
        rest != rings.round(rt, frame),
        "the keys drew no ring round {:?}",
        held.key
    );
}

/// Where the element that holds the keyboard is, or nowhere.
fn focused_rect(rt: &Runtime<App>) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .map_or([0., 0., 0., 0.], |e| e.rect)
}

/// The Rooms page, holding the rooms of the sample data every test window
/// draws.
fn rooms(size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| {
        crate::room_readings(s);
        crate::name_room_scene_alfonsos(s);
        s.show_view_keyed("Rooms");
    });
    settle(&mut rt, 3);
    rt
}

/// The Flows place holding the made-up flows of its `rest` picture.
fn flows(size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| crate::panes::flows::scenes::story(s, "rest"));
    settle(&mut rt, 3);
    rt
}

/// Opens the New room form with a click on the Rooms list's button.
fn new_room(rt: &mut Runtime<App>) {
    let button = key_between(rt, "new-room-", "");
    click(rt, rect_of(rt, &button).expect("the New room button"));
    settle(rt, 2);
    assert_eq!(focused(rt).key.as_deref(), Some("room-title"));
}

#[test]
fn a_click_in_a_text_field_draws_no_ring_and_tab_back_then_does() {
    let size = (1280., 820.);
    let mut rt = rooms(size);
    let mut rings = Rings::new(size);
    new_room(&mut rt);
    // Tab takes the keyboard from the title.
    press_key(&mut rt, Key::Tab);
    settle(&mut rt, 2);
    let title = rect_of(&rt, "room-title").expect("the title field");
    click_then_keys(&mut rt, &mut rings, title, |rt| {
        press_key(rt, Key::Tab);
        press_with(rt, Key::Tab, REVERSE_TAB);
    });
}

#[test]
fn a_budget_field_shows_its_ring_only_for_the_keyboard() {
    use crate::panes::analytics::{budget_edit, budgets_scenes};
    use alfonso_core::panes::spending::Scope;

    let size = (1280., 800.);
    let mut rt = window_of(size);
    rt.update(|s, _| budgets_scenes::approved(s, budgets_scenes::State::Edit));
    settle(&mut rt, 6);
    let pane = budget_edit::pane_of(&rt.state, rt.state.windows.first_id()).unwrap();
    let month = budget_edit::field_key(pane, &Scope::Overall, budget_edit::MONTH);
    let field = rect_of(&rt, &month).unwrap();
    click_then_keys(&mut rt, &mut Rings::new(size), field, |rt| {
        press_with(rt, Key::Tab, REVERSE_TAB);
        press_key(rt, Key::Tab);
    });
}

#[test]
fn a_click_on_a_choice_leaves_the_keyboard_and_tab_there_draws_its_ring() {
    let size = (1280., 820.);
    let mut rt = rooms(size);
    let mut rings = Rings::new(size);
    new_room(&mut rt);
    // The policy already picked, so the click changes nothing else.
    let policy = rect_of(&rt, "join-invited").expect("the picked policy");
    rt.pointer_move(policy[0] + policy[2] / 2., policy[1] + policy[3] / 2.);
    settle(&mut rt, 2);
    let rest = rings.round(&mut rt, policy);
    click(&mut rt, policy);
    settle(&mut rt, 2);
    assert_eq!(focused(&rt).key.as_deref(), Some("room-title"));
    assert!(
        rest == rings.round(&mut rt, policy),
        "the click drew a ring"
    );
    press_key(&mut rt, Key::Tab);
    settle(&mut rt, 2);
    assert!(holds(policy, focused_rect(&rt)), "Tab goes to the choice");
    assert!(rest != rings.round(&mut rt, policy), "Tab drew no ring");
}

#[test]
fn a_click_in_a_rooms_message_box_draws_no_ring_and_return_then_does() {
    let size = (1280., 820.);
    let mut rt = rooms(size);
    let mut rings = Rings::new(size);
    let words = key_between(&rt, "room-words-", "");
    let field = rect_of(&rt, &words).expect("the room's message box");
    click_then_keys(&mut rt, &mut rings, field, |rt| {
        press_key(rt, Key::Escape);
        press_key(rt, Key::Enter);
    });
}

#[test]
fn a_click_in_the_chats_message_box_draws_no_ring_and_return_then_does() {
    let size = (838., 900.);
    let mut rt = window_of(size);
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let name = rt.state.agent(&agent).expect("a Fonso").name.clone();
    rt.update(move |s, _| s.show_alone(agent));
    settle(&mut rt, 2);
    let mut rings = Rings::new(size);
    let field = labelled(&rt, &format!("Message {name}")).expect("the message box");
    click_then_keys(&mut rt, &mut rings, field, |rt| {
        press_key(rt, Key::Escape);
        press_key(rt, Key::Enter);
    });
}

#[test]
fn a_click_in_the_flows_search_draws_no_ring_and_slash_then_does() {
    let size = (1400., 820.);
    let mut rt = flows(size);
    let mut rings = Rings::new(size);
    let search = key_between(&rt, "flows-", "-search");
    let field = rect_of(&rt, &search).expect("the Flows search");
    click_then_keys(&mut rt, &mut rings, field, |rt| {
        // Esc in an empty search gives the keyboard to the pane, and `/`
        // there brings it back to the search.
        press_key(rt, Key::Escape);
        press_key(rt, Key::Text("/".into()));
    });
}

#[test]
fn a_dropdown_closed_by_clicks_draws_no_ring_and_closed_by_keys_does() {
    let size = (1400., 820.);
    let mut rt = flows(size);
    let mut rings = Rings::new(size);
    let button_key = key_between(&rt, "flows-", "-alfonso");
    let button = rect_of(&rt, &button_key).expect("the Fonso menu button");
    let frame = box_of(&rt, button);
    rt.pointer_move(button[0] + button[2] / 2., button[1] + button[3] / 2.);
    settle(&mut rt, 2);
    let rest = rings.round(&mut rt, frame);

    // Open the picker and pick the choice already picked ("Every Alfonso",
    // its first row), both by clicks: focus comes back to the button, with
    // no ring.
    click(&mut rt, button);
    settle(&mut rt, 2);
    let every = rect_of(&rt, "picker-row-0").expect("the picker opened");
    click(&mut rt, every);
    settle(&mut rt, 2);
    rt.pointer_move(button[0] + button[2] / 2., button[1] + button[3] / 2.);
    settle(&mut rt, 2);
    let held = focused(&rt);
    assert_eq!(held.key.as_deref(), Some(button_key.as_str()));
    assert!(!held.focus_visible, "the clicks made focus visible");
    assert!(
        rest == rings.round(&mut rt, frame),
        "the clicks drew a ring round the button"
    );

    // The same by keys: `a` opens the picker and Esc, with nothing typed in
    // its search, closes it.
    press_key(&mut rt, Key::Text("a".into()));
    settle(&mut rt, 2);
    assert!(rect_of(&rt, crate::ui::picker::PANEL).is_some());
    press_key(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    let held = focused(&rt);
    assert_eq!(held.key.as_deref(), Some(button_key.as_str()));
    assert!(held.focus_visible, "the keys left focus hidden");
    assert!(
        rest != rings.round(&mut rt, frame),
        "the keys drew no ring round the button"
    );
}

/// Gives the message box at `field` the keyboard with a click, types `@`
/// and then `keys`, which pick a name from the names list over the box.
/// None of these keys moves focus: the list's keys reach it through the
/// box, which keeps the keyboard throughout. So the box holds the keyboard
/// after the pick, with nothing drawn round it that wasn't there after the
/// click. Returns the element that holds the keyboard after the pick.
fn pick_a_name(
    rt: &mut Runtime<App>,
    rings: &mut Rings,
    field: [f32; 4],
    keys: &[Key],
) -> ElementInfo {
    let frame = box_of(rt, field);
    click(rt, field);
    settle(rt, 2);
    let held = focused(rt);
    assert!(
        holds(frame, held.rect),
        "the click left the keyboard on {:?}",
        held.key
    );
    assert!(!held.focus_visible, "the click made focus visible");
    let rest = rings.round(rt, frame);
    press_key(rt, Key::Text("@".into()));
    settle(rt, 2);
    assert!(rect_of(rt, "mention-list").is_some(), "@ opened no names");
    for key in keys {
        press_key(rt, key.clone());
    }
    settle(rt, 2);
    assert!(
        rect_of(rt, "mention-list").is_none(),
        "the keys picked no name"
    );
    assert_eq!(box_of(rt, field), frame, "the pick moved the box's edge");
    let held = focused(rt);
    assert!(
        holds(frame, held.rect) && held.caret.is_some(),
        "the pick left the keyboard on {:?}",
        held.key
    );
    assert!(
        rest == rings.round(rt, frame),
        "picking a name drew a ring round the box"
    );
    held
}

/// The chat of the rail's first Alfonso, alone on the page, and its message
/// box: the Alfonso's id and where the box's field is.
fn chat(size: (f32, f32)) -> (Runtime<App>, String, [f32; 4]) {
    let mut rt = window_of(size);
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let name = rt.state.agent(&agent).expect("a Fonso").name.clone();
    let id = agent.clone();
    rt.update(move |s, _| s.show_alone(id));
    settle(&mut rt, 2);
    let field = labelled(&rt, &format!("Message {name}")).expect("the message box");
    (rt, agent, field)
}

/// The words in the chat's message box, and how many names in them show as
/// chips.
fn chat_words(rt: &Runtime<App>, agent: &str) -> (String, usize) {
    let edit = &rt
        .state
        .windows
        .first()
        .boxes
        .chat(agent)
        .expect("the chat's box")
        .editor
        .draft
        .after;
    (edit.text.to_string(), edit.pills().count())
}

/// The Rooms page's message box: the room's id and where the box's field is.
fn room_box(rt: &Runtime<App>) -> (String, [f32; 4]) {
    let words = key_between(rt, "room-words-", "");
    let room = words
        .strip_prefix("room-words-")
        .and_then(|rest| rest.split_once('-'))
        .map(|(_, room)| room.to_owned())
        .expect("the box's key names its room");
    (room, rect_of(rt, &words).expect("the room's message box"))
}

/// The words in the room's message box, and how many names in them show as
/// chips.
fn room_words(rt: &Runtime<App>, room: &str) -> (String, usize) {
    let edit = &rt
        .state
        .windows
        .first()
        .boxes
        .room(room)
        .expect("the room's box")
        .draft
        .after;
    (edit.text.to_string(), edit.pills().count())
}

#[test]
fn return_on_a_name_in_the_chats_box_draws_no_ring() {
    let size = (838., 900.);
    let (mut rt, agent, field) = chat(size);
    let mut rings = Rings::new(size);
    let held = pick_a_name(&mut rt, &mut rings, field, &[Key::Enter]);
    assert!(!held.focus_visible, "Return made focus visible");
    let (words, chips) = chat_words(&rt, &agent);
    assert!(words.starts_with('@'), "the box holds {words:?}");
    assert_eq!(chips, 1, "the picked name shows no chip");
    assert!(
        rt.state.data.outbox.sent.is_empty(),
        "Return sent the words"
    );
}

#[test]
fn an_arrow_then_return_on_a_name_in_the_chats_box_draws_no_ring() {
    let size = (838., 900.);
    let (mut rt, agent, field) = chat(size);
    let mut rings = Rings::new(size);
    // Rune counts the arrow as the keys driving focus, but the box draws its
    // ring only when the keys brought focus into it, and they didn't.
    pick_a_name(&mut rt, &mut rings, field, &[Key::Down, Key::Enter]);
    let (words, chips) = chat_words(&rt, &agent);
    assert!(words.starts_with('@'), "the box holds {words:?}");
    assert_eq!(chips, 1, "the picked name shows no chip");
    assert!(
        rt.state.data.outbox.sent.is_empty(),
        "Return sent the words"
    );
}

#[test]
fn return_on_a_name_in_a_rooms_box_draws_no_ring() {
    let size = (1280., 820.);
    let mut rt = rooms(size);
    let mut rings = Rings::new(size);
    let (room, field) = room_box(&rt);
    let held = pick_a_name(&mut rt, &mut rings, field, &[Key::Enter]);
    assert!(!held.focus_visible, "Return made focus visible");
    let (words, chips) = room_words(&rt, &room);
    assert!(words.starts_with('@'), "the box holds {words:?}");
    assert_eq!(chips, 1, "the picked name shows no chip");
}

#[test]
fn an_arrow_then_return_on_a_name_in_a_rooms_box_draws_no_ring() {
    let size = (1280., 820.);
    let mut rt = rooms(size);
    let mut rings = Rings::new(size);
    let (room, field) = room_box(&rt);
    pick_a_name(&mut rt, &mut rings, field, &[Key::Down, Key::Enter]);
    let (words, chips) = room_words(&rt, &room);
    assert!(words.starts_with('@'), "the box holds {words:?}");
    assert_eq!(chips, 1, "the picked name shows no chip");
}
