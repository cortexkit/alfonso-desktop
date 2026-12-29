//! The list Replace… opens in the sheet: which personas stand in it, what
//! Choose does with one, the ways back out of it, and what a sheet for
//! another computer says of making one.

use super::apart::{beside, saved_elsewhere};
use super::*;
use crate::rail::quick_form::READING_PERSONAS;
use crate::rail::quick_replace::{
    BACK, BACK_WORDS, CREATE, CREATE_WORDS, FORK as FORK_LINE, FORK_WORDS, NONE, NOTE, choose_key,
    elsewhere_words, none_words, offer_about_key, title,
};
use crate::source::quick_sessions::saves::replace;

/// The names in the list, each drawn; none where something else stands in
/// its place.
#[track_caller]
pub(super) fn listed(rig: &Rig) -> Option<Vec<String>> {
    let sheet = sheet(rig).expect("the sheet");
    sheet.replacing().expect("the list");
    let names: Vec<String> = sheet
        .offers()?
        .iter()
        .map(|row| row.title.clone())
        .collect();
    for name in &names {
        assert!(drawn_text(&rig.rt, name), "{name:?} is not drawn");
    }
    Some(names)
}

/// The three the sheet holds, by their exact selectors, whether it draws
/// them or the list.
#[track_caller]
pub(super) fn held(rig: &Rig) -> [String; 3] {
    let rows = sheet(rig).expect("the sheet").rows();
    rows.each_ref().map(|row| row.selector.clone())
}

impl Desk {
    /// The sheet's list for the persona at `at`, opened by its Replace….
    #[track_caller]
    fn replaces(&mut self, at: usize) {
        self.clicks(&replace_key(at));
        assert_eq!(sheet(&self.rig).unwrap().replacing(), Some(at));
    }
}

/// The list holds every persona Studio lets quick sessions use but the three
/// in the draft, private ones too. Choose puts exactly that one in the
/// draft, where Save sends it, and what it took the place of can be chosen
/// again.
#[test]
fn replace_lists_what_the_draft_does_not_hold_and_choose_changes_only_the_draft() {
    let mut desk = unplaced().on_studio();
    desk.types("Hello");
    desk.change_personas();
    desk.a.take_captured();
    crate::gate::take_attempted();
    desk.replaces(2);
    assert!(drawn_text(&desk.rig.rt, &title("Code and web")));
    assert!(
        !drawn_text(&desk.rig.rt, EXPLAINS),
        "the three are drawn too"
    );
    assert!(element(&desk.rig.rt, SAVE).is_none());
    // The recorded one that can't be used is named as one that can is.
    assert_eq!(
        listed(&desk.rig).unwrap(),
        ["Forked code helper", "My code helper", "Z private helper"]
    );
    assert!(element(&desk.rig.rt, &choose_key("@example/session-search")).is_none());
    assert_eq!(
        desk.words_in(&offer_about_key(PRIVATE)),
        ["Private quick-session persona."]
    );
    assert_eq!(
        desk.says(&choose_key(PRIVATE)).as_deref(),
        Some("Choose Z private helper")
    );

    desk.clicks(&choose_key(PRIVATE));
    assert_eq!(names(&desk.rig), ["Chat", "Code", "Z private helper"]);
    assert_eq!(held(&desk.rig), [CHAT, CODE, PRIVATE]);
    assert!(
        desk.words_in(&row_key(2))
            .contains(&replaces_words("Code and web"))
    );
    desk.replaces(2);
    assert_eq!(
        listed(&desk.rig).unwrap(),
        ["Code and web", "Forked code helper", "My code helper"]
    );
    desk.clicks(BACK);
    desk.rig.settle();
    assert!(wrote(&desk.a).is_empty(), "the list stored something");
    assert!(crate::gate::take_attempted().is_empty());

    accepts(&desk.a.script, [CHAT, CODE, PRIVATE]);
    desk.saves();
    desk.until_closed();
    assert_eq!(wrote(&desk.a), [stores([CHAT, CODE, PRIVATE])]);
    assert_eq!(desk.box_words(), "Hello");
}

/// Escape and Back go back to the three with the draft as it was. The cross
/// and a press outside close the whole sheet, as they do over the three.
#[test]
fn escape_and_back_keep_the_draft_and_the_cross_closes_the_sheet() {
    let mut desk = unplaced().on_studio();
    desk.types("Hello");
    desk.a.take_captured();
    for way in ["Escape", BACK] {
        desk.change_personas();
        desk.puts(0, FORK);
        desk.replaces(2);
        assert_eq!(hints(&desk.rig), strip(&[("Esc", BACK_WORDS)]), "{way}");
        if way == BACK {
            desk.clicks(BACK);
        } else {
            press(&mut desk.rig.rt, Key::Escape);
        }
        assert_eq!(held(&desk.rig), [FORK, CODE, WEB], "{way}");
        assert_eq!(sheet(&desk.rig).unwrap().replacing(), None, "{way}");
        assert_eq!(focused(&desk.rig.rt), Some(replace_key(2)), "{way}");
        assert_eq!(hints(&desk.rig), strip(&[("Esc", "Cancel")]), "{way}");
        assert!(takes(&desk.rig.rt, SAVE), "{way}");
        press(&mut desk.rig.rt, Key::Escape);
        crate::dialog::discard::let_go(&mut desk.rig.rt);
        assert!(sheet(&desk.rig).is_none(), "{way}: Escape cancels there");
    }
    for way in ["outside", CLOSE_BUTTON] {
        desk.change_personas();
        desk.replaces(1);
        if way == "outside" {
            desk.rig.rt.frame(1.);
            click(&mut desk.rig.rt, [2., 790., 2., 2.]);
            settle(&mut desk.rig.rt, 2);
        } else {
            settle_gate(&mut desk.rig.rt);
            desk.clicks(way);
        }
        assert!(sheet(&desk.rig).is_none(), "{way}");
        assert_eq!(shown(&desk.rig), Some(desk.id), "{way}");
    }
    desk.rig.settle();
    assert!(wrote(&desk.a).is_empty());
    assert_eq!(desk.box_words(), "Hello");
}

/// By keyboard alone: Return on Replace… opens the list, Tab goes round it,
/// Return on Choose chooses and gives the keyboard back to Replace…. Return
/// on the sheet itself chooses nothing.
#[test]
fn the_keyboard_alone_replaces_a_persona() {
    let mut desk = unplaced().on_studio();
    desk.change_personas();
    desk.a.take_captured();
    let tab_to = |desk: &mut Desk, key: &str| {
        for _ in 0..12 {
            if focused(&desk.rig.rt).as_deref() == Some(key) {
                return;
            }
            press(&mut desk.rig.rt, Key::Tab);
        }
        panic!("Tab never reached {key}");
    };
    tab_to(&mut desk, &replace_key(1));
    press(&mut desk.rig.rt, Key::Enter);
    assert_eq!(sheet(&desk.rig).unwrap().replacing(), Some(1));
    assert_eq!(focused(&desk.rig.rt).as_deref(), Some(SURFACE));
    press(&mut desk.rig.rt, Key::Enter);
    assert_eq!(sheet(&desk.rig).unwrap().replacing(), Some(1));
    let mut reached = Vec::new();
    loop {
        press(&mut desk.rig.rt, Key::Tab);
        let at = focused(&desk.rig.rt).unwrap_or_default();
        if reached.contains(&at) || reached.len() > 12 {
            break;
        }
        reached.push(at);
    }
    // Making one is not offered for another computer.
    let expected = [
        CLOSE_BUTTON.to_owned(),
        choose_key(FORK),
        choose_key(CUSTOM),
        choose_key(PRIVATE),
        BACK.to_owned(),
    ];
    for key in &expected {
        assert!(reached.contains(key), "{key} not in {reached:?}");
    }
    assert!(!reached.iter().any(|at| at == FORK_LINE || at == CREATE));

    tab_to(&mut desk, &choose_key(CUSTOM));
    press(&mut desk.rig.rt, Key::Enter);
    assert_eq!(held(&desk.rig), [CHAT, CUSTOM, WEB]);
    assert_eq!(focused(&desk.rig.rt), Some(replace_key(1)));
    press(&mut desk.rig.rt, Key::Enter);
    tab_to(&mut desk, BACK);
    press(&mut desk.rig.rt, Key::Enter);
    assert_eq!(held(&desk.rig), [CHAT, CUSTOM, WEB]);
    assert!(wrote(&desk.a).is_empty());
}

/// With nothing else a quick session could use there, the list says so.
#[test]
fn a_computer_with_only_its_three_says_there_is_no_other() {
    let desk = unplaced();
    let mut only = personas_of("read-default");
    only["result"]["candidates"]
        .as_array_mut()
        .unwrap()
        .retain(|one| {
            [CHAT, CODE, WEB]
                .iter()
                .any(|three| one["persona"] == *three)
        });
    desk.a.script.always("session.personas", only);
    let mut desk = desk.on_studio();
    desk.change_personas();
    desk.replaces(0);
    assert_eq!(listed(&desk.rig).unwrap(), Vec::<String>::new());
    assert_eq!(desk.says(NONE).as_deref(), Some(&*none_words(STUDIO)));
}

/// While nobody can tell what Studio offers now, the list gives way to the
/// line that says so, and nothing can be chosen. Once read, it lists what
/// Studio has then.
#[test]
fn the_list_waits_while_the_personas_are_read_again() {
    let mut desk = unplaced().on_studio();
    let (other, second) = beside(&mut desk);
    desk.change_personas();
    desk.puts(0, FORK);
    desk.replaces(2);
    let read = desk.a.hold_next("session.personas");
    desk.a.lose_next("session.set_personas");
    let mut later = read_of([CHAT, CODE, WEB]);
    later["result"]["candidates"]
        .as_array_mut()
        .unwrap()
        .retain(|one| one["persona"] != CUSTOM);
    desk.a.script.always("session.personas", later);
    saved_elsewhere(&mut desk.rig, &other, second, [CUSTOM, CODE, WEB]);
    desk.until_says(READING_PERSONAS);
    assert_eq!(listed(&desk.rig), None);
    assert!(element(&desk.rig.rt, &choose_key(PRIVATE)).is_none());
    desk.rig.rt.update(|s, tx| {
        assert!(!saves::choose(s, FIRST, 2, PRIVATE), "chosen unread");
        replace::choose(s, PRIVATE, tx);
    });
    assert_eq!(held(&desk.rig), [FORK, CODE, WEB]);
    read.send(()).unwrap();
    desk.rig
        .until("the list again", |rig| listed(rig).is_some());
    assert_eq!(listed(&desk.rig).unwrap(), ["Chat", "Z private helper"]);
    // A press drawn before for one that went chooses nothing.
    desk.rig.rt.update(|s, tx| replace::choose(s, CUSTOM, tx));
    assert_eq!(held(&desk.rig), [FORK, CODE, WEB]);
    assert_eq!(sheet(&desk.rig).unwrap().replacing(), Some(2));
}

/// The persona editor writes this computer's personas alone. A sheet for
/// Studio says where to make one instead, and no way to the editor opens it,
/// reads or writes anything on this computer, or touches the draft: not
/// while Studio is there, not once its link is lost, and not where the form
/// went to this computer under the sheet.
#[test]
fn a_sheet_for_another_computer_never_opens_this_computers_editor() {
    use crate::source::persona_list;
    let mut desk = unplaced();
    // This computer could make one: the sheet isn't its own.
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = asked.clone();
    desk.rig.ready_here();
    desk.rig.rt.update(move |s, _| {
        persona_list::offer_all(s);
        s.data.agent_dialogs.calls = Some(Box::new(move |op, _| {
            record.lock().unwrap().push(op);
            Err(subc_client_rs::CallError::OutcomeUnknown("lost".into()))
        }));
    });
    let mut desk = desk.on_studio();
    desk.types("Hello");
    desk.change_personas();
    desk.puts(0, FORK);
    desk.replaces(2);
    for (key, words) in [(FORK_LINE, FORK_WORDS), (CREATE, CREATE_WORDS)] {
        let line = element(&desk.rig.rt, key).expect("drawn");
        assert!(line.disabled && !line.focusable, "{words}");
        assert_eq!(line.label.as_deref(), Some(words));
        desk.clicks(key);
    }
    assert_eq!(
        desk.says(NOTE).as_deref(),
        Some("To copy or create a persona, open Catalog in Alfonso on Studio.")
    );
    assert_eq!(desk.says(NOTE), Some(elsewhere_words(STUDIO)));

    let tries = |desk: &mut Desk, case: &str| {
        for make in [
            replace::create as fn(&mut App, &mut rune::Tx),
            |s, tx| replace::fork(s, CODE, tx),
            |s, tx| replace::fork(s, PRIVATE, tx),
        ] {
            desk.rig.rt.update(make);
        }
        settle(&mut desk.rig.rt, 3);
        assert_eq!(held(&desk.rig), [FORK, CODE, WEB], "{case}");
        assert_eq!(sheet(&desk.rig).unwrap().replacing(), Some(2), "{case}");
    };
    tries(&mut desk, "Studio is there");
    desk.rig.link("fa", None);
    desk.until_says("Studio can\u{2019}t be reached.");
    tries(&mut desk, "its link is lost");

    // The form goes to this computer in the very press that would open it.
    let id = desk.id;
    desk.rig.rt.update(move |s, tx| {
        forms::pick_computer(s, id, &key(HERE));
        assert_eq!(forms::form(s, id).unwrap().picks().owner, Some(key(HERE)));
        replace::create(s, tx);
        assert!(sheet_in(s, FIRST).is_some_and(|sheet| sheet.owner == key(A)));
    });
    desk.until_closed();
    assert_eq!(desk.box_words(), "Hello");
    assert!(asked.lock().unwrap().is_empty(), "asked this computer");
    let personas: Vec<String> = desk
        .rig
        .service()
        .received()
        .into_iter()
        .map(|got| got.op)
        .filter(|op| op.starts_with("persona.") || op == "session.set_personas")
        .collect();
    assert_eq!(personas, Vec::<String>::new());
    assert!(wrote(&desk.a).is_empty());
}
