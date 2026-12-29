//! The Catalog's private personas and persona buttons, in a window: the
//! rows `persona.list` gives, what each card's buttons open, presses that
//! land on a card drawn before a change, the keyboard, and the list's read.

use alfonso_core::panes::catalog::Pick;
use alfonso_core::panes::persona_editor::{Drawn, Offers, Origin, Press, Start, Subject, Tab};
use alfonso_core::wire::Link;
use alfonso_core::wire::persona_authoring::SlotReference;
use alfonso_core::wire::persona_authoring::private::list_reply;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::Chip;
use super::persona_card::USED_BY_KEY;
use super::persona_scenes::{CODE, reviewer};
use super::personas::{button_key, drawn_now, press_as_drawn};
use crate::dialog::Dialog;
use crate::screen_tests::buttons::scene;
use crate::screen_tests::{click, press_return, rect_of, settle};
use crate::state::App;

const SIZE: (f32, f32) = (1280., 800.);

fn side(rt: &Runtime<App>) -> u64 {
    super::scenes::side_pane(&rt.state)
}

fn list_pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .windows
        .scene()
        .view
        .root
        .panes()
        .iter()
        .find(|(_, kind)| *kind == crate::views::Component::Catalog)
        .map(|(id, _)| *id)
        .expect("the Catalog place shows its list")
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.text.as_deref() == Some(words) && !element.exiting)
}

/// The words of the element `key`, when it is drawn.
fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .and_then(|element| element.text)
}

/// The top of the text `words`.
fn top_of(rt: &Runtime<App>, words: &str) -> f32 {
    rt.elements()
        .into_iter()
        .find(|element| element.text.as_deref() == Some(words) && !element.exiting)
        .unwrap_or_else(|| panic!("{words} is drawn"))
        .rect[1]
}

fn dialog(rt: &Runtime<App>) -> Option<&Dialog> {
    rt.state.windows.first().dialog.as_ref()
}

/// The key of the element holding the keyboard.
fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

/// The editor's start, when the editor is open.
fn editor_start(rt: &Runtime<App>) -> Option<Start> {
    match dialog(rt)? {
        Dialog::PersonaEditor(opened) => {
            assert_eq!(opened.entry().origin, Origin::Catalog);
            Some(opened.entry().start.clone())
        }
        _ => None,
    }
}

fn press_button(rt: &mut Runtime<App>, press: Press) {
    let pane = side(rt);
    let rect = rect_of(rt, &button_key(pane, press))
        .unwrap_or_else(|| panic!("{} is drawn", press.words()));
    click(rt, rect);
    settle(rt, 2);
}

#[test]
fn a_private_persona_is_listed_under_yours_and_its_card_offers_four_buttons() {
    let rt = scene("persona-editor-private", SIZE);
    assert!(shows(&rt, "Reviewer"));
    assert!(shows(&rt, "Yours"));
    assert!(shows(&rt, "Private on Studio"));
    assert!(shows(&rt, "Code 2.0.0"), "copied from Code 2.0.0");
    assert!(shows(
        &rt,
        "A private copy does not follow updates to Code."
    ));
    let pane = side(&rt);
    for press in [Press::Edit, Press::Fork, Press::Publish, Press::Delete] {
        assert!(
            rect_of(&rt, &button_key(pane, press)).is_some(),
            "{}",
            press.words()
        );
    }
    // Who uses it, between its facts and the notes under them.
    assert!(shows(&rt, "USED BY"));
    assert_eq!(
        text_of(&rt, USED_BY_KEY).as_deref(),
        Some("Mira and quick-session slot 0")
    );
    let used_by = rect_of(&rt, USED_BY_KEY).expect("who uses it is drawn")[1];
    assert!(top_of(&rt, "Code 2.0.0") < used_by);
    assert!(used_by < top_of(&rt, "Publish only if you want to share it publicly."));
}

#[test]
fn personas_page_groups_rows_and_opens_the_private_actions() {
    let mut rt = scene("catalog-personas-list", SIZE);
    assert!(top_of(&rt, "Yours") < top_of(&rt, "Morning assistant"));
    assert!(top_of(&rt, "Morning assistant") < top_of(&rt, "Reviewer"));
    assert!(top_of(&rt, "Reviewer") < top_of(&rt, "From CortexKit"));
    assert!(top_of(&rt, "From CortexKit") < top_of(&rt, "Assistant"));
    let pane = list_pane(&rt);
    let more = format!("{}-More…", super::row_key(pane, &Pick::Private(reviewer())));
    let more = rect_of(&rt, &more).expect("More… beside Reviewer");
    click(&mut rt, more);
    settle(&mut rt, 2);
    assert!(shows(&rt, Press::Fork.words()));
    assert!(shows(&rt, Press::Delete.words()));
}

#[test]
fn edit_and_fork_open_the_editor_on_the_private_persona() {
    let mut rt = scene("persona-editor-private", SIZE);
    press_button(&mut rt, Press::Edit);
    assert_eq!(
        editor_start(&rt),
        Some(Start::Edit {
            slot: reviewer(),
            title: "Reviewer".into()
        })
    );
    assert!(shows(&rt, "Edit Reviewer"));

    let mut rt = scene("persona-editor-private", SIZE);
    press_button(&mut rt, Press::Fork);
    assert_eq!(
        editor_start(&rt),
        Some(Start::ForkPrivate {
            slot: reviewer(),
            title: "Reviewer".into()
        })
    );
}

#[test]
fn publish_opens_the_preparation_and_delete_its_own_confirmation_naming_the_computer() {
    let mut rt = scene("persona-editor-private", SIZE);
    press_button(&mut rt, Press::Publish);
    assert!(matches!(dialog(&rt), Some(Dialog::PersonaPublish(_))));
    assert!(shows(&rt, "Prepare Reviewer for publication"));

    let mut rt = scene("persona-editor-private", SIZE);
    press_button(&mut rt, Press::Delete);
    assert!(matches!(dialog(&rt), Some(Dialog::PersonaSave(_))));
    assert!(shows(&rt, "Delete Reviewer?"));
    assert!(shows(&rt, "Reviewer \u{b7} Private on Studio"));
}

#[test]
fn fork_on_an_installed_persona_copies_its_installed_release() {
    let mut rt = scene("persona-editor-update", SIZE);
    let pane = side(&rt);
    for press in [Press::Edit, Press::Publish, Press::Delete] {
        assert!(rect_of(&rt, &button_key(pane, press)).is_none());
    }
    press_button(&mut rt, Press::Fork);
    let Some(Start::ForkCatalog { release, title }) = editor_start(&rt) else {
        panic!("the editor opens on a copy of Code");
    };
    assert_eq!(release.name.as_str(), CODE);
    // The installed version, not the newer one the Catalog lists.
    assert_eq!(release.version.as_str(), "2.0.0");
    assert_eq!(title, "Code");
    assert!(shows(&rt, "Make a copy of Code"));
}

#[test]
fn new_persona_opens_the_editor_on_a_new_persona_and_esc_hands_back_to_it() {
    let mut rt = scene("persona-editor-private", SIZE);
    let list = list_pane(&rt);
    let rect = rect_of(&rt, &button_key(list, Press::New)).expect("New persona… is drawn");
    click(&mut rt, rect);
    settle(&mut rt, 2);
    assert_eq!(editor_start(&rt), Some(Start::New));
    assert!(shows(&rt, "Private on Studio"));
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt, 2);
    assert!(dialog(&rt).is_none());
    assert_eq!(focused(&rt), Some(button_key(list, Press::New)));
}

/// N presses the one button that stands over the list, and nothing where
/// none does.
#[test]
fn n_presses_the_button_over_the_list() {
    let press = |rt: &mut Runtime<App>, list: u64| {
        rt.update(move |s, tx| {
            let n = KeyEvent {
                key: Key::Text("n".into()),
                mods: Mods::default(),
            };
            crate::panes::catalog::key(s, list, &n, tx);
        });
        settle(rt, 2);
    };
    let mut rt = scene("persona-editor-private", SIZE);
    let list = list_pane(&rt);
    press(&mut rt, list);
    assert_eq!(editor_start(&rt), Some(Start::New));

    let mut rt = scene("persona-editor-private", SIZE);
    let list = list_pane(&rt);
    rt.update(|s, _| s.windows.scene_mut().panes.catalog.chip = Chip::McpServers);
    settle(&mut rt, 2);
    press(&mut rt, list);
    assert!(matches!(dialog(&rt), Some(Dialog::AddServer(_))));

    let mut rt = scene("persona-editor-private", SIZE);
    let list = list_pane(&rt);
    rt.update(|s, _| s.windows.scene_mut().panes.catalog.chip = Chip::Skills);
    settle(&mut rt, 2);
    press(&mut rt, list);
    assert!(dialog(&rt).is_none());
}

/// The keyboard alone: the arrows reach the private persona's row, and
/// Return on a card's focused button opens what it names.
#[test]
fn the_keyboard_picks_the_private_row_and_presses_a_cards_button() {
    let mut rt = scene("persona-editor-private", SIZE);
    let list = list_pane(&rt);
    rt.update(|s, _| s.windows.scene_mut().panes.catalog.pick = None);
    settle(&mut rt, 1);
    rt.update(move |s, tx| {
        let down = KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        };
        assert!(crate::panes::catalog::key(s, list, &down, tx));
    });
    settle(&mut rt, 2);
    assert_eq!(
        rt.state.windows.first().panes.catalog.pick,
        Some(Pick::Private(reviewer()))
    );
    let edit = button_key(side(&rt), Press::Edit);
    rt.update(move |_, tx| crate::ui::focus(tx, edit));
    settle(&mut rt, 2);
    press_return(&mut rt, false);
    settle(&mut rt, 2);
    assert!(matches!(editor_start(&rt), Some(Start::Edit { .. })));

    // The editor's tabs answer the arrows while one of them has the keyboard.
    let tab = |rt: &Runtime<App>| match dialog(rt) {
        Some(Dialog::PersonaEditor(opened)) => opened.tab(),
        _ => panic!("the editor is open"),
    };
    assert_eq!(tab(&rt), Tab::Persona);
    assert!(focused(&rt).is_some_and(|key| key.ends_with("-tab-Persona")));
    for (key, then) in [
        (Key::Right, Tab::Tools),
        (Key::Right, Tab::Skills),
        (Key::Left, Tab::Tools),
    ] {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(&mut rt, 2);
        assert_eq!(tab(&rt), then);
    }
}

/// Presses `press` as drawn with `drawn`, on the side pane.
fn press_drawn(rt: &mut Runtime<App>, drawn: Drawn, press: Press) {
    let pane = side(rt);
    rt.update(move |s, tx| press_as_drawn(s, pane, &drawn, press, tx));
    settle(rt, 2);
}

/// A card's buttons act only on the card as it is drawn now: a press drawn
/// before the persona in its place changed, or before the connection was
/// made again, opens nothing; one drawn now opens what it names.
#[test]
fn a_cards_button_drawn_before_a_change_opens_nothing() {
    for press in [Press::Edit, Press::Fork, Press::Publish, Press::Delete] {
        let mut rt = scene("persona-editor-private", SIZE);
        let drawn = drawn_now(&rt.state, rt.state.windows.first_id()).expect("a card");
        assert!(matches!(drawn.subject, Some(Subject::Private { .. })));

        // Another persona's card, as one drawn before the list changed.
        let mut other = drawn.clone();
        other.subject = Some(Subject::Private {
            slot: alfonso_core::wire::persona_authoring::SlotReference::parse(&format!(
                "local:persona-reviewer@{}",
                "b2".repeat(32)
            ))
            .unwrap(),
            title: "Reviewer".into(),
        });
        press_drawn(&mut rt, other, press);
        assert!(dialog(&rt).is_none(), "{press:?} from another card");

        // The same card over a connection made since.
        let mut earlier = drawn.clone();
        earlier.generation += 1;
        press_drawn(&mut rt, earlier, press);
        assert!(dialog(&rt).is_none(), "{press:?} over another connection");

        press_drawn(&mut rt, drawn, press);
        assert!(dialog(&rt).is_some(), "{press:?} drawn now");
    }
}

/// New persona… drawn over an earlier connection to the computer opens
/// nothing.
#[test]
fn new_persona_drawn_over_an_earlier_connection_opens_nothing() {
    let mut rt = scene("persona-editor-private", SIZE);
    let fresh = Drawn {
        subject: None,
        ..drawn_now(&rt.state, rt.state.windows.first_id()).unwrap()
    };
    let mut earlier = fresh.clone();
    earlier.generation += 1;
    press_drawn(&mut rt, earlier, Press::New);
    assert!(dialog(&rt).is_none());
    press_drawn(&mut rt, fresh, Press::New);
    assert_eq!(editor_start(&rt), Some(Start::New));
}

/// Only the buttons the computer can answer for are drawn, the note about
/// publishing only beside Publish…, and a press that began on a button since
/// gone opens nothing.
#[test]
fn a_button_goes_when_the_computer_no_longer_serves_what_it_does() {
    let offer = |rt: &mut Runtime<App>, offers: Offers| {
        rt.update(move |s, _| s.data.persona_list.offers = offers);
        settle(rt, 2);
    };
    let mut rt = scene("persona-editor-private", SIZE);
    let (list, card) = (list_pane(&rt), side(&rt));
    let drawn = drawn_now(&rt.state, rt.state.windows.first_id()).unwrap();
    let shown = |rt: &Runtime<App>| -> Vec<Press> {
        [
            (list, Press::New),
            (card, Press::Edit),
            (card, Press::Fork),
            (card, Press::Publish),
            (card, Press::Delete),
        ]
        .into_iter()
        .filter(|&(pane, press)| rect_of(rt, &button_key(pane, press)).is_some())
        .map(|(_, press)| press)
        .collect()
    };
    let note = "Publish only if you want to share it publicly.";
    assert_eq!(shown(&rt).len(), 5);
    assert!(shows(&rt, note));

    offer(&mut rt, Offers::without_publish());
    assert_eq!(
        shown(&rt),
        [Press::New, Press::Edit, Press::Fork, Press::Delete]
    );
    assert!(!shows(&rt, note));
    press_drawn(&mut rt, drawn.clone(), Press::Publish);
    assert!(dialog(&rt).is_none());

    offer(&mut rt, Offers::default());
    assert_eq!(shown(&rt), []);
    assert!(shows(&rt, "Reviewer"), "the persona itself stays");
    for press in [Press::Edit, Press::Fork, Press::Delete] {
        press_drawn(&mut rt, drawn.clone(), press);
        assert!(dialog(&rt).is_none(), "{}", press.words());
    }

    offer(&mut rt, Offers::ALL);
    press_drawn(&mut rt, drawn, Press::Edit);
    assert!(editor_start(&rt).is_some());
}

/// The pinned `persona.list` reply.
fn pinned_reply() -> Vec<u8> {
    recorded_list(include_str!(
        "../../../fixtures/persona-authoring-v1.1/save-ops.json"
    ))
}

/// The `persona.list` reply recorded in the `save-ops.json` samples `file`.
fn recorded_list(file: &str) -> Vec<u8> {
    let samples: Value = serde_json::from_str(file).unwrap();
    serde_json::to_vec(&samples["samples"]["list"]["reply"]).unwrap()
}

/// The list is read once per connection, while wanted; a new connection
/// drops what the last one read and reads again.
#[test]
fn the_list_is_read_once_per_connection_while_the_catalog_wants_it() {
    let mut rt = scene("catalog-scope-persona", SIZE);
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = asked.clone();
    rt.update(move |s, _| {
        let reply = pinned_reply();
        crate::shown::Shown::quiet(&mut s.data.persona_list).calls =
            Some(Box::new(move |op, params| {
                assert_eq!(op, alfonso_core::wire::Op::CorePersonaList);
                assert_eq!(params, json!({}));
                count.set(count.get() + 1);
                Ok(reply.clone())
            }));
        // Not wanted: nothing is read.
        *s.data.link = Link::Connected {
            modules: 1,
            ready: 1,
        };
        crate::source::persona_list::poll(s, false);
    });
    assert_eq!(asked.get(), 0);
    assert!(rt.state.data.persona_list.list().is_none());
    rt.update(|s, _| {
        crate::source::persona_list::poll(s, true);
        crate::source::persona_list::poll(s, true);
    });
    assert_eq!(asked.get(), 1);
    assert_eq!(rt.state.data.persona_list.list().unwrap().rows().len(), 3);
    let generation = rt.state.data.persona_list.generation;
    rt.update(|s, _| {
        *s.data.link = Link::Connecting;
        crate::source::persona_list::poll(s, true);
    });
    assert!(rt.state.data.persona_list.list().is_none());
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 1,
            ready: 1,
        };
        crate::source::persona_list::poll(s, true);
    });
    assert_eq!(asked.get(), 2);
    assert_eq!(rt.state.data.persona_list.generation, generation + 1);
    assert!(rt.state.data.persona_list.list().is_some());
}

/// `persona.list` answered with the pinned reply while the flag it returns is
/// up, and refused as by a service that is starting while it is down; and how
/// often it was asked.
fn answering(
    rt: &mut Runtime<App>,
) -> (
    std::rc::Rc<std::cell::Cell<bool>>,
    std::rc::Rc<std::cell::Cell<usize>>,
) {
    let up = std::rc::Rc::new(std::cell::Cell::new(false));
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let (answers, count) = (up.clone(), asked.clone());
    rt.update(move |s, _| {
        let reply = pinned_reply();
        crate::shown::Shown::quiet(&mut s.data.persona_list).calls = Some(Box::new(move |_, _| {
            count.set(count.get() + 1);
            if answers.get() {
                Ok(reply.clone())
            } else {
                Err(subc_client_rs::CallError::OutcomeUnknown(
                    "the service is starting".into(),
                ))
            }
        }));
        // The connection is new, so nothing read before it stands.
        *s.data.link = Link::Connecting;
        crate::source::persona_list::poll(s, true);
        *s.data.link = Link::Connected {
            modules: 1,
            ready: 1,
        };
    });
    (up, asked)
}

/// The app's poll steps, `later` seconds after the last ones.
fn polled(rt: &mut Runtime<App>, later: f64) {
    rt.frame(later);
    rt.update(|s, _| {
        crate::source::persona_list::poll(s, true);
        crate::source::persona_list::poll(s, true);
    });
    settle(rt, 2);
}

/// The person's own personas were never read: the list says so with Try
/// again, rather than look as if there were none, and is read again by itself
/// further and further apart.
#[test]
fn personas_that_could_not_be_read_are_said_and_read_again() {
    use alfonso_core::panes::catalog::PERSONAS_UNREAD;

    let mut rt = scene("catalog-scope-persona", SIZE);
    let (up, asked) = answering(&mut rt);
    polled(&mut rt, 0.);
    assert_eq!(asked.get(), 1);
    assert!(shows(&rt, PERSONAS_UNREAD));
    polled(&mut rt, 29.);
    assert_eq!(asked.get(), 1, "not yet");
    polled(&mut rt, 2.);
    assert_eq!(asked.get(), 2, "after half a minute");
    polled(&mut rt, 31.);
    assert_eq!(asked.get(), 2, "a second failure waits longer");

    // Try again asks at once.
    up.set(true);
    let button = rect_of(&rt, "catalog-try-personas-again").expect("Try again is shown");
    click(&mut rt, button);
    polled(&mut rt, 0.);
    assert_eq!(asked.get(), 3);
    assert!(!shows(&rt, PERSONAS_UNREAD));
    assert_eq!(rt.state.data.persona_list.list().unwrap().rows().len(), 3);
}

/// A save reads the list again. When that read fails, the personas shown
/// before stay, and the next read brings the saved one.
#[test]
fn a_failed_read_after_a_save_keeps_the_personas_shown() {
    use alfonso_core::panes::catalog::PERSONAS_UNREAD;

    let mut rt = scene("catalog-scope-persona", SIZE);
    let (up, asked) = answering(&mut rt);
    up.set(true);
    polled(&mut rt, 0.);
    assert_eq!(asked.get(), 1);

    up.set(false);
    rt.update(|s, _| crate::source::persona_list::reread(s));
    polled(&mut rt, 0.);
    assert_eq!(asked.get(), 2);
    let kept = rt.state.data.persona_list.list();
    assert_eq!(kept.expect("the last list stays").rows().len(), 3);
    assert!(!shows(&rt, PERSONAS_UNREAD));

    up.set(true);
    polled(&mut rt, 31.);
    assert_eq!(asked.get(), 3, "read again by itself");
    polled(&mut rt, 1_000.);
    assert_eq!(asked.get(), 3, "a list that was read is left alone");
}

/// A package without a title is headed with its short name, and its full name
/// stands under that, on a persona's page as on every other package's.
#[test]
fn a_catalog_persona_is_headed_with_its_short_name() {
    let rt = scene("catalog-scope-persona", SIZE);
    let name = "catalog-side-name";
    assert_eq!(
        text_of(&rt, name).as_deref(),
        Some("@cortexkit/persona-cto")
    );
    let [x, y, _, _] = rect_of(&rt, name).unwrap();
    let mut words = rt.elements().into_iter().filter(|e| !e.exiting);
    assert!(
        words.any(|e| {
            e.text.as_deref() == Some("persona-cto")
                && e.rect[0] >= x
                && e.rect[1] < y
                && y - e.rect[1] < 40.
        }),
        "the short name stands right over the full one"
    );
}

/// A persona's page says what every other package's page says of it.
#[test]
fn a_catalog_persona_has_the_rows_of_every_package() {
    let rt = scene("catalog-scope-persona", SIZE);
    let says = |label: &str| {
        let words = rt.elements().into_iter().filter(|e| !e.exiting);
        let mut labels = words.filter_map(|e| e.label);
        labels.any(|said| said.starts_with(label))
    };
    for row in ["Kind: Persona", "Publisher: CortexKit", "Version: 1.0.0"] {
        assert!(says(row), "{row:?} is missing");
    }
    assert!(says("Here: "));
}

// --- Who uses a private persona ---------------------------------------------------

/// The recorded rows' versions, by the digest in their slot references.
const FORKED: &str = "ec31cf8c90147f6d58f8feda590622b8f5a952063616d01289b2bd60c4d0bfc7";
const TRIAGE_V1: &str = "d7346c5f239ccb41a668d808e777285b96d76d97b10d6c63b09537c2e71c7b0b";
const TRIAGE_V2: &str = "623dbcf3733a221952c4f6d35218d1267c553809faf8bd6f7b45fd6dc38e9830";
const UNUSED: &str = "53c24a7563e848d49a1ac06688182f80885039925365e45734b187c135a65847";

fn slot(slug: &str, digest: &str) -> SlotReference {
    SlotReference::parse(&format!("local:persona-{slug}@{digest}")).unwrap()
}

/// The Catalog's private personas replaced with the list in `reply`.
fn with_list(rt: &mut Runtime<App>, reply: &[u8]) {
    let list = list_reply(Ok(reply)).expect("the recorded list");
    rt.update(move |s, _| crate::source::persona_list::scene(s, list));
    settle(rt, 2);
}

/// Picks the private persona `slot` and checks its card is the one drawn.
fn pick_private(rt: &mut Runtime<App>, slot: SlotReference) {
    let picked = slot.clone();
    rt.update(move |s, _| s.windows.scene_mut().panes.catalog.pick = Some(Pick::Private(picked)));
    settle(rt, 2);
    let drawn = drawn_now(&rt.state, rt.state.windows.first_id()).expect("a card");
    assert!(
        matches!(&drawn.subject, Some(Subject::Private { slot: shown, .. }) if *shown == slot),
        "{slot}'s card is drawn"
    );
    assert!(rect_of(rt, "catalog-side-name").is_some());
}

/// Each persona the recorded list holds, picked, says under USED BY who
/// uses it, in the words its own row gives.
#[test]
fn the_private_card_says_who_uses_each_recorded_persona() {
    let mut rt = scene("persona-editor-private", SIZE);
    with_list(
        &mut rt,
        &recorded_list(include_str!(
            "../../../fixtures/persona-authoring-v1.2/save-ops.json"
        )),
    );
    for (slot, words) in [
        (slot("forked", FORKED), "Quick-session slot 1"),
        (
            slot("triage", TRIAGE_V1),
            "Alpha, quick-session slot 0 and quick-session slot 2",
        ),
        // Known to be used by nothing.
        (slot("unused", UNUSED), "Not used"),
    ] {
        pick_private(&mut rt, slot.clone());
        assert!(shows(&rt, "USED BY"), "{slot}");
        assert_eq!(text_of(&rt, USED_BY_KEY).as_deref(), Some(words), "{slot}");
    }
    // The list shows each persona's latest version only, so the row of
    // Triage's earlier version has no card and its words show nowhere.
    let earlier = slot("triage", TRIAGE_V2);
    rt.update(move |s, _| s.windows.scene_mut().panes.catalog.pick = Some(Pick::Private(earlier)));
    settle(&mut rt, 2);
    assert!(!shows(
        &rt,
        "Alpha (version 3), quick-session slot 0 (version 3) and quick-session slot 2 (version 3)"
    ));
}

/// A list from a service that doesn't say who uses its personas leaves
/// the whole section out: unknown is never shown as "Not used".
#[test]
fn the_private_card_leaves_who_uses_it_out_when_the_list_doesnt_say() {
    let mut rt = scene("persona-editor-private", SIZE);
    with_list(&mut rt, &pinned_reply());
    for slot in [slot("forked", FORKED), slot("triage", TRIAGE_V1)] {
        pick_private(&mut rt, slot.clone());
        assert!(!shows(&rt, "USED BY"), "{slot}");
        assert_eq!(text_of(&rt, USED_BY_KEY), None, "{slot}");
        assert!(!shows(&rt, "Not used"), "{slot}");
    }
}

/// An installed Catalog persona's card doesn't take who uses it from the
/// private list, even while that list says who uses its own personas.
#[test]
fn an_installed_personas_card_has_no_private_used_by_line() {
    let rt = scene("persona-editor-update", SIZE);
    let drawn = drawn_now(&rt.state, rt.state.windows.first_id()).expect("a card");
    assert!(matches!(drawn.subject, Some(Subject::Installed { .. })));
    assert!(rect_of(&rt, "catalog-side-name").is_some());
    assert_eq!(text_of(&rt, USED_BY_KEY), None);
    assert!(!shows(&rt, "Mira and quick-session slot 0"));
}
