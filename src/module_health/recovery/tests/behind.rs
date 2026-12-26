//! The workspace behind the page: what stays as it was and comes back, what
//! the page stops from acting there, and what the doctor over the page and
//! setup in front of it keep.

use alfonso_core::gate::{Awaiting, Gate, Operation, PresenceFacts, Press};
use alfonso_core::notify::Opens;
use rune::{PointerButton, Tx};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::*;
use crate::source::screen_reader::{Recorder, Target, perform};
use crate::state::FIRST;

const SURFACE: &str = crate::dialog::SURFACE;

fn connected() -> Link {
    Link::Connected {
        modules: 4,
        ready: 4,
    }
}

fn link(rt: &mut Runtime<App>, link: Link) {
    rt.update(|s, _| *s.data.link = link);
    settle(rt, 3);
}

fn page_comes(rt: &mut Runtime<App>) {
    link(rt, Link::Recovery(untrusted()));
    assert!(rect_of(rt, RECOVERY).is_some(), "the page is up");
}

fn page_leaves(rt: &mut Runtime<App>) {
    link(rt, connected());
    assert!(rect_of(rt, RECOVERY).is_none() && frame_drawn(rt));
}

/// A window on the page `name` with its usual frame.
fn workspace(name: &str) -> Runtime<App> {
    let mut rt = window_of(APPROVED);
    rt.update(|s, _| {
        *s.data.link = connected();
        s.show_page(name);
    });
    settle(&mut rt, 3);
    assert!(frame_drawn(&rt));
    rt
}

fn type_words(rt: &mut Runtime<App>, words: &str) {
    for letter in words.chars() {
        rt.key(KeyEvent {
            key: Key::Text(letter.to_string()),
            mods: Mods::default(),
        });
    }
    settle(rt, 2);
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    texts(rt).iter().any(|text| text.contains(words))
}

/// The dialog that renames a page, with `words` typed in place of its title.
fn rename_page_as(rt: &mut Runtime<App>, words: &str) {
    rt.update(|s, _| crate::dialog::rename_page::open(s, FIRST));
    settle(rt, 3);
    type_words(rt, words);
    assert!(renaming(rt) && says(rt, words));
}

fn renaming(rt: &Runtime<App>) -> bool {
    matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::RenamePage(_))
    )
}

/// Writes `words` in the message box of the chat the page shows.
fn draft(rt: &mut Runtime<App>, words: &str) {
    let field = drawn(rt)
        .into_iter()
        .find(|e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("chat-words-"))
        })
        .expect("a chat's message box is drawn");
    click(rt, field.rect);
    type_words(rt, words);
    assert!(says(rt, words));
}

fn settled(rt: &mut Runtime<App>) {
    rt.set_live_visible(true);
    rt.window_focus(true);
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        *s.windows.first_mut().window_active = true;
    });
    settle(rt, 2);
}

fn operation(target: &str) -> Operation {
    Operation {
        kind: "test.write",
        target: target.into(),
        choice: String::new(),
    }
}

fn pointer_on(rt: &mut Runtime<App>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is not drawn"));
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    (x, y)
}

/// Lets `seconds` go by on the window's clock, in short frames.
fn pass(rt: &mut Runtime<App>, seconds: f64) {
    for _ in 0..(seconds * 20.).ceil() as usize {
        rt.frame(0.05);
    }
}

#[test]
fn a_draft_and_a_dialog_come_back_after_the_doctor_opened_over_the_page() {
    let mut rt = workspace("Focus");
    draft(&mut rt, "A first draft");
    rename_page_as(&mut rt, "Harbor");

    page_comes(&mut rt);
    assert!(rect_of(&rt, SURFACE).is_none() && !says(&rt, "Harbor"));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));

    // Twice, so a second opening finds what the first one gave back.
    for _ in 0..2 {
        tap(&mut rt, DOCTOR);
        assert!(doctor_open(&rt));
        assert_eq!(rt.state.windows.first().covered_dialogs.len(), 1);
        let surfaces = drawn(&rt)
            .into_iter()
            .filter(|e| e.key.as_deref() == Some(SURFACE));
        assert_eq!(surfaces.count(), 1, "the dialog under the doctor is drawn");
        assert!(!says(&rt, "Harbor"));
        press_key(&mut rt, Key::Escape);
        assert!(!doctor_open(&rt) && rect_of(&rt, RECOVERY).is_some());
        assert!(rect_of(&rt, SURFACE).is_none(), "a dialog over the page");
        assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));
    }

    page_leaves(&mut rt);
    assert!(renaming(&rt) && says(&rt, "Harbor"));
    // The field has the keyboard, and takes the title it holds.
    press_key(&mut rt, Key::Enter);
    assert!(!renaming(&rt));
    assert_eq!(rt.state.view_of(FIRST).title(), "Harbor");
    assert!(says(&rt, "A first draft"), "the draft is gone");
}

/// The page can leave while the doctor stands over it: the doctor stays, over
/// the dialog the page hid.
#[test]
fn a_doctor_opened_over_the_page_stays_when_the_page_leaves() {
    let mut rt = workspace("Focus");
    rename_page_as(&mut rt, "Harbor");
    page_comes(&mut rt);
    tap(&mut rt, DOCTOR);
    let keyboard = keyboard_at(&rt);
    page_leaves(&mut rt);
    assert!(doctor_open(&rt));
    assert_eq!(keyboard_at(&rt), keyboard);
    press_key(&mut rt, Key::Escape);
    assert!(renaming(&rt) && says(&rt, "Harbor"));
}

#[test]
fn setup_as_a_sheet_survives_the_doctor_over_the_page() {
    let mut rt = with(APPROVED, |s| {
        crate::dialog::setup::scenes::settings_setup(s);
        crate::dialog::setup::scenes::show(s, "setup-words");
    });
    link(&mut rt, connected());
    let word = crate::ui::secret_words::field_key("setup-word", 0);
    focus(&mut rt, &word);
    type_words(&mut rt, "orchard");
    let sheet = rect_of(&rt, SURFACE).expect("setup stands as a sheet");
    let shown = texts(&rt);

    page_comes(&mut rt);
    assert!(rect_of(&rt, SURFACE).is_none());
    tap(&mut rt, DOCTOR);
    assert!(doctor_open(&rt));
    press_key(&mut rt, Key::Escape);
    assert!(rect_of(&rt, SURFACE).is_none() && rect_of(&rt, RECOVERY).is_some());
    assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));

    page_leaves(&mut rt);
    assert_eq!(rect_of(&rt, SURFACE), Some(sheet));
    assert_eq!(texts(&rt), shown, "setup shows something else");
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Setup(_))
    ));
}

#[test]
fn a_doctor_open_before_the_page_stays_over_it_and_then_gives_it_the_keyboard() {
    let mut rt = workspace("Focus");
    rt.update(|s, _| s.open_doctor(FIRST, CalledFrom::CommandList, None, None));
    settle(&mut rt, 3);
    let (keyboard, surface) = (keyboard_at(&rt), rect_of(&rt, SURFACE));
    assert!(keyboard.is_some() && surface.is_some());

    page_comes(&mut rt);
    assert!(doctor_open(&rt) && !frame_drawn(&rt));
    assert_eq!(keyboard_at(&rt), keyboard, "the doctor lost the keyboard");
    assert_eq!(rect_of(&rt, SURFACE), surface, "the doctor moved");

    press_key(&mut rt, Key::Escape);
    assert!(!doctor_open(&rt));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));
}

/// What the window shows and holds of the workspace.
#[derive(Debug, PartialEq)]
struct Workspace {
    page: String,
    pages: usize,
    rail_open: bool,
    dialog: bool,
    menu: bool,
    notices: bool,
    approvals: bool,
    letters: bool,
}

fn workspace_of(s: &App) -> Workspace {
    let window = s.windows.first();
    Workspace {
        page: s.view_of(FIRST).title().to_owned(),
        pages: s.views().len(),
        rail_open: *window.rail_open,
        dialog: window.dialog.is_some(),
        menu: window.menu.is_some(),
        notices: window.notices_panel.is_open(),
        approvals: window.approvals_panel.is_some(),
        letters: *window.pane_letters,
    }
}

#[test]
fn the_workspaces_keys_and_a_mouses_back_do_nothing_on_the_page() {
    // Each of them does something in the workspace, or the test says nothing.
    type Act = Box<dyn Fn(&mut Runtime<App>)>;
    let key = |key: char| -> Act {
        Box::new(move |rt| {
            rt.key(KeyEvent {
                key: Key::Command(key),
                mods: Mods {
                    cmd: true,
                    ..Mods::default()
                },
            })
        })
    };
    let acts: [(&str, Act); 6] = [
        ("the command list", key('k')),
        ("Settings", key(',')),
        ("the rail", key('\\')),
        ("a new page", key('t')),
        (
            "pane letters",
            Box::new(|rt| {
                rt.key(KeyEvent {
                    key: Key::Text("g".into()),
                    mods: Mods::default(),
                })
            }),
        ),
        (
            "a mouse's Back",
            Box::new(|rt| {
                rt.button_down(300., 700., PointerButton::Back);
                rt.button_up(300., 700., PointerButton::Back);
            }),
        ),
    ];
    for (what, act) in acts {
        let window = || {
            let mut rt = workspace("Focus");
            for title in ["Chats", "Focus"] {
                rt.update(|s, tx| {
                    let page = s.views().iter().find(|page| page.title() == title);
                    let id = page.unwrap().id.clone();
                    s.open_view(&id, tx);
                });
                rt.frame(0.);
            }
            rt.update(|_, tx| tx.blur());
            settle(&mut rt, 3);
            let before = workspace_of(&rt.state);
            (rt, before)
        };
        let (mut rt, before) = window();
        act(&mut rt);
        settle(&mut rt, 3);
        assert_ne!(workspace_of(&rt.state), before, "{what} did nothing");

        let (mut rt, before) = window();
        page_comes(&mut rt);
        assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));
        act(&mut rt);
        settle(&mut rt, 3);
        assert_eq!(workspace_of(&rt.state), before, "{what} on the page");
        // Nor with the keyboard nowhere, as after a press on bare space.
        rt.update(|_, tx| tx.blur());
        rt.frame(0.);
        act(&mut rt);
        settle(&mut rt, 3);
        assert_eq!(workspace_of(&rt.state), before, "{what} with no focus");
    }
}

#[test]
fn a_press_held_on_the_workspace_as_the_page_appears_does_nothing() {
    // Without the page, letting go opens the command list.
    let mut rt = workspace("Focus");
    let (x, y) = pointer_on(&mut rt, "search");
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().dialog.is_some());

    let mut rt = window_of(APPROVED);
    let (live, control) = LinkControl::start();
    rt.update(|s, _| {
        s.model.source = alfonso_core::model::Source::Live;
        *s.data.link = Link::Connecting;
        *s.live = Some(live);
    });
    settle(&mut rt, 3);
    let before = workspace_of(&rt.state);
    let (x, y) = pointer_on(&mut rt, "search");
    control.attempt().send(Link::Recovery(untrusted())).unwrap();
    let _timer = control.timer(1);
    refresh(&mut rt);
    assert!(rect_of(&rt, RECOVERY).is_some());
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(workspace_of(&rt.state), before);
    assert!(rect_of(&rt, RECOVERY).is_some() && take_pressed().is_empty());
}

/// A control held down acts only once it was held long enough. The page ends
/// the hold on one of the workspace's, so it never acts behind the page.
#[test]
fn a_hold_on_the_workspace_ends_when_the_page_appears() {
    let mut rt = workspace("Focus");
    settled(&mut rt);
    let held = operation("held");
    rt.update(|s, tx| {
        s.begin_command_hold(
            held.clone(),
            crate::state::command_hold::Input::Pointer,
            Press::Direct,
            tx,
        );
        assert!(s.windows.first().holds.is_holding());
    });
    rt.update(|s, _| *s.data.link = Link::Recovery(untrusted()));
    rt.frame(0.);
    rt.update(|s, _| {
        let now = crate::gate::now(s);
        assert!(!s.windows.first().holds.is_holding());
        assert!(!s.windows.first().gate.authorized(&held, now));
    });
}

#[test]
fn a_command_picked_just_before_the_page_opens_nothing_but_the_doctor() {
    use crate::panes::commands::Pending;
    for doctor in [false, true] {
        let mut rt = workspace("Focus");
        rt.update(|s, tx| {
            let picked = if doctor {
                Pending::Doctor
            } else {
                Pending::Settings(alfonso_core::panes::settings::Page::default(), None)
            };
            *s.windows.first_mut().pending_command = Some((picked, tx.clock()));
            *s.data.link = Link::Recovery(untrusted());
        });
        settle(&mut rt, 3);
        assert_eq!(doctor_open(&rt), doctor);
        page_leaves(&mut rt);
        assert_eq!(rt.state.view_of(FIRST).title(), "Focus");
    }
}

/// With two windows, the shortcut that closes one works on the page too, also
/// with a dialog hidden behind it.
#[test]
fn the_close_shortcut_closes_a_window_whose_dialog_the_page_hides() {
    let mut rt = workspace("Focus");
    crate::windows::let_tests_open_windows();
    rt.update(crate::windows::new_window);
    settle(&mut rt, 2);
    let b = rt.shared_window_keys()[0].to_owned();
    page_comes(&mut rt);
    rt.with_window(&b, |window| {
        window.update(|s, tx: &mut Tx| {
            let here = s.windows.id_of(tx.window_key());
            crate::dialog::rename_page::open(s, here);
        });
        settle(window, 3);
        assert!(rect_of(window, RECOVERY).is_some());
        window.key(KeyEvent {
            key: Key::Command('w'),
            mods: Mods {
                cmd: true,
                ..Mods::default()
            },
        });
        settle(window, 2);
    });
    settle(&mut rt, 3);
    assert_eq!(rt.state.windows.iter().count(), 1);
}

#[test]
fn a_notifications_click_opens_nothing_behind_the_page_nor_after_it() {
    let ask = |s: &App| Opens::Ask(s.model.asks[0].id.clone());
    let clicked = |rt: &mut Runtime<App>| {
        rt.update(move |s, _| {
            let opens = ask(s);
            s.windows.first_mut().notice_clicks.push(opens.into());
        });
        settle(rt, 3);
        assert!(rt.state.windows.first().notice_clicks.is_empty());
    };
    // In the workspace the click opens what it names.
    let mut rt = workspace("Focus");
    clicked(&mut rt);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Ask(_))
    ));

    let mut rt = workspace("Focus");
    rename_page_as(&mut rt, "Harbor");
    // One already waits for the window as the page appears.
    rt.update(move |s, _| {
        let opens = ask(s);
        s.windows.first_mut().notice_clicks.push(opens.into());
        *s.data.link = Link::Recovery(untrusted());
    });
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().notice_clicks.is_empty());
    assert!(renaming(&rt) && rect_of(&rt, RECOVERY).is_some());
    // One comes while the page shows, and one with the doctor over it.
    clicked(&mut rt);
    assert!(renaming(&rt) && rect_of(&rt, SURFACE).is_none());
    tap(&mut rt, DOCTOR);
    let doctor = rect_of(&rt, SURFACE);
    clicked(&mut rt);
    assert!(doctor_open(&rt) && rect_of(&rt, SURFACE) == doctor);
    assert_eq!(rt.state.windows.first().covered_dialogs.len(), 1);
    press_key(&mut rt, Key::Escape);

    page_leaves(&mut rt);
    settle(&mut rt, 5);
    assert!(renaming(&rt) && says(&rt, "Harbor"));
    assert!(rt.state.windows.first().covered_dialogs.is_empty());
}

/// What a press allowed and nothing has used yet goes in every window as soon
/// as the answer is in, also in one the system draws no frame of.
#[test]
fn what_a_press_allowed_goes_with_the_answer_in_every_window() {
    let mut rt = window_of(APPROVED);
    crate::windows::let_tests_open_windows();
    rt.update(crate::windows::new_window);
    settle(&mut rt, 2);
    let (live, control) = LinkControl::start();
    let facts = PresenceFacts {
        computer: "workshop".into(),
        remote: "key".into(),
        device_fingerprint: "desk".into(),
        pairing_id: "pairing".into(),
    };
    rt.update(|s, _| {
        s.model.source = alfonso_core::model::Source::Live;
        *s.data.link = Link::Connecting;
        *s.live = Some(live);
        let now = crate::gate::now(s);
        for window in s.windows.iter_mut() {
            *window.gate = Gate::settled(now);
            window
                .gate
                .press_expecting_presence(
                    &operation("card"),
                    Press::Direct,
                    facts.clone(),
                    Awaiting::Details(1),
                    now,
                )
                .unwrap();
            window
                .gate
                .authorize(operation("write"), Press::Direct, now)
                .unwrap();
        }
    });
    control.attempt().send(Link::Recovery(untrusted())).unwrap();
    let _timer = control.timer(1);
    // Only the first window draws.
    refresh(&mut rt);
    rt.update(|s, _| {
        let now = crate::gate::now(s);
        assert_eq!(s.windows.iter().count(), 2);
        for window in s.windows.iter() {
            assert!(!window.gate.authorized(&operation("write"), now));
            assert!(!window.gate.expects_presence(&facts, now));
        }
    });
}

/// The window was active and unmoved for the gate's half second before the
/// page came, and it neither moved nor stopped being active since, so the
/// first press on the page counts.
#[test]
fn the_first_press_on_the_page_counts_and_an_earlier_one_no_longer_does() {
    let mut rt = workspace("Focus");
    rt.update(|s, _| {
        let now = crate::gate::now(s);
        let number = s.windows.number(FIRST);
        *s.windows.first_mut().gate = Gate::default();
        s.windows.first_mut().gate.set_active(number, true, now);
    });
    pass(&mut rt, 0.6);
    let _ = crate::gate::take_authorized();
    rt.update(|s, tx| {
        assert!(s.authorizes("workspace", &operation("before"), tx));
        *s.data.link = Link::Recovery(untrusted());
    });
    rt.frame(0.);
    assert!(rect_of(&rt, RECOVERY).is_some());
    rt.update(|s, tx| {
        assert!(!s.consumes(FIRST, &operation("before")));
        assert!(
            s.allows("page", &operation("page"), tx),
            "refused as too soon"
        );
    });
    assert_eq!(crate::gate::take_authorized(), [operation("page")]);
}

/// A screen reader's press writes only once the computer has confirmed it. The
/// page ends that wait: a confirmation that comes just after the page has gone
/// writes nothing, and leaves a press made since, for the same write or for
/// another, to be used once.
#[test]
fn a_write_waiting_for_the_computers_check_ends_with_the_page() {
    use std::cell::Cell;
    use std::rc::Rc;
    // The write that waits, and the press made after the page, if any.
    for (page, fresh) in [
        (false, None),
        (true, None),
        (true, Some("waits")),
        (true, Some("another")),
    ] {
        let mut rt = workspace("Focus");
        settled(&mut rt);
        let written = Rc::new(Cell::new(0));
        let count = written.clone();
        rt.update(move |s, tx| {
            s.data.sign_ins_transport_epoch = Some(8);
            s.screen_reader.recorded = Some(Recorder::new(8));
            perform(
                s,
                tx,
                "flow-uninstall",
                "Write something".into(),
                Press::Direct,
                Target::new(|_, _| Some(operation("waits")), |_, _| true),
                move |_, _| count.set(count.get() + 1),
            );
        });
        let _ = crate::gate::take_authorized();
        if page {
            page_comes(&mut rt);
            page_leaves(&mut rt);
        }
        if let Some(target) = fresh {
            rt.update(|s, _| {
                let own = Press::Direct;
                assert!(s.authorizes_press(FIRST, "fresh", &operation(target), own));
            });
        }
        let now = crate::gate::now(&rt.state);
        let asks = &mut rt.state.screen_reader.recorded.as_mut().unwrap().asks;
        assert_eq!(asks.len(), 1, "the press asks one check");
        let waited = asks[0].answer(Outcome::Confirmed { window_ms: 0 }, now);
        assert_eq!(waited, !page, "whether the write still waits");
        settle(&mut rt, 4);
        assert_eq!(written.get(), usize::from(!page), "{page} {fresh:?}");
        if let Some(target) = fresh {
            rt.update(|s, _| {
                assert!(s.consumes(FIRST, &operation(target)), "the press is gone");
                assert!(!s.consumes(FIRST, &operation(target)), "used twice");
            });
        }
        let passed: Vec<_> = fresh.or((!page).then_some("waits")).into_iter().collect();
        let passed: Vec<_> = passed.into_iter().map(operation).collect();
        assert_eq!(crate::gate::take_authorized(), passed);
    }
}

/// Apply on a risky fix acts only after it was held down. A hold begun in the
/// doctor before the page came goes on over the page.
#[test]
fn a_doctor_already_open_keeps_a_hold_on_its_fix() {
    let mut rt = with((1400., 1000.), |s| {
        crate::dialog::doctor::scenes::show(s, "doctor-fix-steps-risky");
    });
    settled(&mut rt);
    let apply = drawn(&rt)
        .into_iter()
        .filter_map(|e| e.key)
        .find(|key| key.starts_with("doctor-apply-"))
        .expect("Apply is drawn");
    pointer_on(&mut rt, &apply);
    assert!(rt.state.windows.first().holds.is_holding());
    page_comes(&mut rt);
    assert!(doctor_open(&rt) && rt.state.windows.first().holds.is_holding());
    assert!(rt.state.doctor_check.fix.recordings.is_empty());
    pass(&mut rt, 3.2);
    assert_eq!(rt.state.doctor_check.fix.recordings.len(), 1);
}

/// Stop setup acts only after it was held down. Setup standing as the whole
/// window keeps that hold, and a sheet the page hides loses it.
#[test]
fn setup_keeps_a_hold_as_the_whole_window_and_loses_it_as_a_hidden_sheet() {
    use crate::dialog::setup::scenes;
    for whole in [true, false] {
        let mut rt = with(
            APPROVED,
            if whole {
                |s| scenes::window(s, "setup-progress")
            } else {
                |s| {
                    scenes::settings_setup(s);
                    scenes::show(s, "setup-progress");
                }
            },
        );
        if !whole {
            link(&mut rt, connected());
        }
        settled(&mut rt);
        rt.update(|s, _| drop(s.setup_run.take_inputs()));
        pointer_on(&mut rt, "setup-stop");
        assert!(rt.state.windows.first().holds.is_holding());
        link(&mut rt, Link::Recovery(untrusted()));
        assert_eq!(rect_of(&rt, RECOVERY).is_some(), !whole);
        pass(&mut rt, 3.2);
        let mut sent = 0;
        rt.update(|s, _| sent = s.setup_run.take_inputs().len());
        assert_eq!(sent, usize::from(whole), "as the whole window: {whole}");
        assert!(!rt.state.windows.first().holds.is_holding());
    }
}
