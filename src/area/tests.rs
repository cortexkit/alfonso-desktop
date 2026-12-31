//! The table of the areas, the state each keeps in a window, and how a dialog
//! of an area closes. The areas stand above this library, so the pane, the state
//! and the dialogs here are made up: they say what each test wants of one.

use std::sync::OnceLock;

use rune::{Key, Mods, Runtime, el};

use super::*;
use crate::dialog::{
    CLOSE_BUTTON, Foot, Frame, Ground, Head, SURFACE,
    discard::{self, DISCARD, KEEP},
};
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::state::FIRST;
use crate::views::COMPUTERS_PLACE;

const NOTHING: Areas = Areas {
    panes: &[],
    states: &[],
    scenes: &[],
    after_stats: &[],
    can_ask_again: &[],
};

/// The table of this library's own tests, which have no area. One that shows
/// the pane of an area fails, and belongs above that area.
pub(super) static NONE: Areas = NOTHING;

/// The one pane of an area that a table has to have, with nothing on it.
const BACKUP: AreaPane = AreaPane {
    component: Component::Backup,
    draw: |_, _| None,
    opening_ready: None,
    key: |_, _, _, _| false,
    hints: |_| Hints::default(),
    stops: |_, _| Vec::new(),
    own_arrows: |_, _| false,
    keeps_tab: |_, _| false,
};

static WHOLE: Areas = Areas {
    panes: &[BACKUP],
    ..NOTHING
};

const CHAT: AreaPane = AreaPane {
    component: Component::Chat,
    ..BACKUP
};

#[test]
#[should_panic(expected = "the table of the window's areas was set twice")]
fn the_table_is_set_once() {
    let held = OnceLock::new();
    set_in(&held, &WHOLE);
    assert!(held.get().is_some(), "the first table is kept");
    set_in(&held, &WHOLE);
}

#[test]
#[should_panic(expected = "0 areas give the pane \"Backup & Restore\", and one has to")]
fn a_table_without_an_areas_pane_is_refused_at_the_start() {
    set_in(&OnceLock::new(), &NONE);
}

#[test]
#[should_panic(expected = "2 areas give the pane \"Backup & Restore\", and one has to")]
fn a_pane_given_twice_is_refused_at_the_start() {
    static TWICE: Areas = Areas {
        panes: &[BACKUP, BACKUP],
        ..NOTHING
    };
    set_in(&OnceLock::new(), &TWICE);
}

#[test]
#[should_panic(expected = "which the library draws itself")]
fn a_pane_the_library_draws_is_refused_from_an_area() {
    static CHAT_TOO: Areas = Areas {
        panes: &[BACKUP, CHAT],
        ..NOTHING
    };
    set_in(&OnceLock::new(), &CHAT_TOO);
}

#[test]
#[should_panic(expected = "no area gives the pane \"Backup & Restore\"")]
fn a_pane_nobody_gives_is_no_empty_pane() {
    NONE.pane(Component::Backup);
}

#[test]
fn a_pane_the_library_draws_is_asked_of_no_area() {
    assert!(NONE.pane(Component::Chat).is_none());
    assert!(WHOLE.pane(Component::Chat).is_none());
    assert!(WHOLE.pane(Component::Backup).is_some());
}

#[derive(Default)]
struct Notes {
    pages_left: usize,
}

impl AreaState for Notes {
    fn leave_view(&mut self) {
        self.pages_left += 1;
    }
}

/// The state of another area.
struct Marks;

impl AreaState for Marks {
    fn leave_view(&mut self) {}
}

#[test]
fn a_window_finds_each_areas_state_by_its_type() {
    let mut states = AreaStates(vec![Box::new(Marks), Box::new(Notes::default())]);
    states.leave_view();
    assert_eq!(states.of::<Notes>().pages_left, 1);
    states.of_mut::<Notes>().pages_left = 7;
    assert_eq!(states.of::<Notes>().pages_left, 7);
}

#[test]
#[should_panic(expected = "no area gives a window the state alfonso_desktop::area::tests::Notes")]
fn a_state_that_is_missing_is_named() {
    AreaStates(vec![Box::new(Marks)]).of::<Notes>();
}

#[test]
#[should_panic(expected = "two areas give a window the state alfonso_desktop::area::tests::Notes")]
fn a_state_that_is_there_twice_is_named() {
    let two: Vec<Box<dyn AreaState>> = vec![Box::new(Notes::default()), Box::new(Notes::default())];
    AreaStates(two).of_mut::<Notes>();
}

/// A made-up dialog, and what it answers.
#[derive(Default)]
struct Made {
    holds_changes: bool,
    gone: bool,
    /// The keys it was asked about.
    keys: usize,
}

impl AreaDialog for Made {
    fn draw(&self, s: &InWindow, _: [f32; 2]) -> Drawing {
        Frame {
            width: 400.,
            label: "Made up".into(),
            ground: Ground::Flat(s.palette.sheet),
            focus_surface: true,
            scroll: false,
            head: Head::new(s, "Made up"),
            body: el().h(80.),
            foot: Foot::new([]),
        }
        .into()
    }

    fn on_key(&self) -> Option<DialogKey> {
        Some(|s, ev, tx| {
            let made = s.windows.get_mut(tx.window_key()).dialog.as_mut();
            if let Some(made) = made.and_then(Dialog::as_area_mut::<Self>) {
                made.keys += 1;
            }
            ev.key == Key::Text("x".into())
        })
    }

    fn kind(&self) -> Kind {
        Kind::Form
    }

    fn on_closing(&self, _: &App) -> OnClosing {
        if self.holds_changes {
            OnClosing::Asks(("Let it go?", "It is kept nowhere."))
        } else {
            OnClosing::Nothing
        }
    }

    fn in_front(&self, _: &App) -> bool {
        false
    }

    fn held(&self) -> Option<Held> {
        None
    }

    fn return_focus(&self, s: &App) -> Option<String> {
        let (pane, _) = s.shown_panes(FIRST)[0];
        Some(crate::holder::pane_key(pane))
    }

    fn gone(&self, _: &App) -> bool {
        self.gone
    }

    fn document(&self) -> Option<&document::Opened> {
        None
    }
}

/// Another made-up dialog of an area, in every answer the same.
struct Other(Made);

impl AreaDialog for Other {
    fn draw(&self, s: &InWindow, window: [f32; 2]) -> Drawing {
        self.0.draw(s, window)
    }

    fn on_key(&self) -> Option<DialogKey> {
        None
    }

    fn kind(&self) -> Kind {
        self.0.kind()
    }

    fn on_closing(&self, s: &App) -> OnClosing {
        self.0.on_closing(s)
    }

    fn in_front(&self, s: &App) -> bool {
        self.0.in_front(s)
    }

    fn held(&self) -> Option<Held> {
        self.0.held()
    }

    fn return_focus(&self, s: &App) -> Option<String> {
        self.0.return_focus(s)
    }

    fn gone(&self, s: &App) -> bool {
        self.0.gone(s)
    }

    fn document(&self) -> Option<&document::Opened> {
        self.0.document()
    }
}

fn open(made: Made) -> Runtime<App> {
    let mut rt = window_of((1200., 800.));
    rt.update(|s, _| s.open_dialog(FIRST, Dialog::Of(Box::new(made))));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, SURFACE).is_some(), "the dialog is drawn");
    rt
}

fn is_open(rt: &Runtime<App>) -> bool {
    rt.state.windows.first().dialog.is_some()
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

/// One way to close a dialog: its name, and doing it.
type Closing = (&'static str, fn(&mut Runtime<App>));

/// The three ways a person closes a dialog.
fn closings() -> [Closing; 3] {
    [
        ("Escape", |rt| key(rt, Key::Escape)),
        ("the cross", |rt| {
            let cross = rect_of(rt, CLOSE_BUTTON).expect("the head has its cross");
            click(rt, cross);
            settle(rt, 3);
        }),
        ("a click beside it", |rt| {
            let surface = rect_of(rt, SURFACE).unwrap();
            click(rt, [surface[0] / 2., 700., 1., 1.]);
            settle(rt, 3);
        }),
    ]
}

#[test]
fn a_dialog_of_an_area_closes_each_way_and_gives_the_keyboard_back() {
    for (how, close) in closings() {
        let mut rt = open(Made::default());
        close(&mut rt);
        assert!(!is_open(&rt), "{how} closes it");
        let pane = crate::holder::pane_key(rt.state.shown_panes(FIRST)[0].0);
        let elements = rt.elements();
        let focused = elements.iter().find(|element| element.focused);
        assert_eq!(
            focused.and_then(|element| element.key.as_deref()),
            Some(pane.as_str()),
            "after {how}"
        );
    }
}

#[test]
fn a_dialog_of_an_area_asks_each_time_before_it_loses_something() {
    for (how, close) in closings() {
        let mut rt = open(Made {
            holds_changes: true,
            ..Made::default()
        });
        close(&mut rt);
        assert!(is_open(&rt), "{how} leaves it open");
        let keep = rect_of(&rt, KEEP).unwrap_or_else(|| panic!("{how} asks first"));
        click(&mut rt, keep);
        settle(&mut rt, 3);
        assert!(is_open(&rt) && rect_of(&rt, DISCARD).is_none(), "{how}");
        close(&mut rt);
        discard::let_go(&mut rt);
        assert!(!is_open(&rt), "{how}, and then Discard");
    }
}

#[test]
fn a_dialog_of_an_area_goes_with_what_it_is_about() {
    let mut rt = open(Made::default());
    let mut follow = |gone: bool| {
        rt.update(move |s, tx| {
            let dialog = s.windows.first_mut().dialog.as_mut();
            dialog.unwrap().as_area_mut::<Made>().unwrap().gone = gone;
            crate::dialog::close_if_away(s, tx);
        });
        settle(&mut rt, 2);
        is_open(&rt)
    };
    assert!(follow(false), "it stays while that is there");
    assert!(!follow(true), "it closes once that is gone");
}

#[test]
fn a_dialog_of_an_area_takes_its_keys_and_leaves_escape_to_close_it() {
    let mut rt = open(Made::default());
    key(&mut rt, Key::Text("x".into()));
    let dialog = rt.state.windows.first().dialog.as_ref().unwrap();
    assert_eq!(dialog.as_area::<Made>().unwrap().keys, 1);
    assert!(
        dialog.as_area::<Other>().is_none(),
        "found only by its type"
    );
    key(&mut rt, Key::Escape);
    assert!(!is_open(&rt));
}

/// Every area's dialog stands in one variant of [`Dialog`], so a question
/// about losing changes has to tell them apart by more than that.
#[test]
fn a_question_about_one_areas_dialog_is_not_asked_of_another() {
    let mut rt = open(Made {
        holds_changes: true,
        ..Made::default()
    });
    key(&mut rt, Key::Escape);
    assert!(discard::asks(&rt.state, FIRST));
    *rt.state.windows.first_mut().dialog = Some(Dialog::Of(Box::new(Other(Made::default()))));
    assert!(!discard::asks(&rt.state, FIRST));
}

#[test]
fn making_a_recovery_key_brings_the_window_that_has_it_forward() {
    use crate::dialog::one_holder::{answer_raises, take_raised};
    use crate::screen_tests::window_draws::{in_window, two_windows};
    use alfonso_core::one_holder::Activation;

    let place = |s: &App, which: Option<&str>| s.view_of(which).template_name().to_owned();
    let new_key = |s: &mut App, tx: &mut Tx| {
        let on = Recovery::NewKey;
        go(s, Go::Recovery { on }, tx);
    };
    let (mut rt, b) = two_windows();
    rt.update(new_key);
    assert_eq!(place(&rt.state, None), sign_ins::TITLE);
    assert!(rt.state.windows.get(None::<&str>).dialog.is_some());

    let before = place(&rt.state, Some(&b));
    answer_raises(Activation::Activated);
    take_raised();
    in_window(&mut rt, &b, new_key);
    assert_eq!(take_raised(), ["main"], "the first window comes forward");
    assert!(rt.state.windows.get(Some(b.as_str())).dialog.is_none());
    assert_eq!(place(&rt.state, Some(&b)), before, "and no page changes");
}

#[test]
fn the_strip_and_computers_open_no_dialog() {
    let to = [
        (
            Go::Recovery {
                on: Recovery::Strip,
            },
            sign_ins::TITLE,
        ),
        (
            Go::Computers {
                on: Computers::List,
            },
            COMPUTERS_PLACE,
        ),
        (
            Go::Computers {
                on: Computers::Account,
            },
            COMPUTERS_PLACE,
        ),
    ];
    for (to, place) in to {
        let mut rt = window_of((1400., 900.));
        rt.update(|s, tx| go(s, to, tx));
        settle(&mut rt, 3);
        assert_eq!(rt.state.view_of(FIRST).template_name(), place);
        assert!(!is_open(&rt));
    }
}
