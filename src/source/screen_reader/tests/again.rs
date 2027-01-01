//! The check any control gets without asking for it: what the gate refused
//! is asked about, and a confirmation lets the same press through once,
//! while the window still shows what it showed.

use alfonso_core::gate::{Gate, Operation, Press};
use alfonso_core::wire::user_notices::Action as Notice;
use rune::Runtime;

use super::super::played::{answer, begin, questions, says_to_press_again};
use super::super::{ALREADY_OPEN, UNAVAILABLE};
use crate::menu::{Item, Opened};
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{settle, window_of};
use crate::state::{App, FIRST};

fn operation(kind: &'static str, target: &str) -> Operation {
    Operation {
        kind,
        target: target.into(),
        choice: String::new(),
    }
}

fn leave() -> Operation {
    operation("account.leave", "")
}

fn window() -> Runtime<App> {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    begin(&mut rt);
    rt
}

/// A press that comes with no pointer and no physical key, for `operation`.
fn press(rt: &mut Runtime<App>, operation: &Operation) -> bool {
    let mut passed = false;
    rt.update(|s, tx| passed = s.allows("control", operation, tx));
    settle(rt, 2);
    passed
}

/// The same after the person confirmed it.
fn confirmed() -> Runtime<App> {
    let mut rt = window();
    assert!(!press(&mut rt, &leave()));
    assert_eq!(questions(&rt), ["Leave the account"]);
    answer(&mut rt, true);
    assert!(says_to_press_again(&rt));
    rt
}

fn spoken(rt: &Runtime<App>) -> Vec<&'static str> {
    let recorder = rt.state.screen_reader.recorded.as_ref().unwrap();
    recorder.spoken.iter().map(|(_, words)| *words).collect()
}

#[test]
fn a_confirmation_lets_the_same_press_through_once() {
    let mut rt = confirmed();
    assert!(press(&mut rt, &leave()));
    assert!(!press(&mut rt, &leave()), "it was used");
    assert_eq!(questions(&rt).len(), 2, "so the next press asks again");
}

#[test]
fn a_confirmation_ends_after_ten_seconds() {
    let mut rt = confirmed();
    rt.update(|s, _| s.gate_clock += 10.5);
    assert!(!press(&mut rt, &leave()));
}

/// The confirmation was given for what the window showed. A page, a dialog
/// or a menu that comes in between ends it, even one that has gone again.
#[test]
fn a_confirmation_ends_when_the_window_shows_something_else() {
    type Change = fn(&mut Runtime<App>);
    let changes: [(&str, Change); 5] = [
        ("page", |rt| {
            rt.update(|s, tx| s.open_view("Transcripts", tx));
            settle(rt, 2);
            rt.update(|s, tx| s.open_view("Focus", tx));
        }),
        ("dialog", |rt| {
            rt.update(|s, _| s.open_dialog(FIRST, crate::dialog::Dialog::SettingsChange));
        }),
        ("menu", |rt| {
            rt.update(|s, tx| {
                Opened::new("nowhere".into(), "Commands", Vec::new()).show(s, tx);
            });
        }),
        ("connection", |rt| {
            rt.update(|s, _| s.screen_reader.recorded.as_mut().unwrap().epoch = 9);
        }),
        ("move", |rt| {
            rt.update(|s, _| {
                let first = s.windows.first_id();
                crate::gate::placed(s, first, [0., 0., 1280., 800.]);
                crate::gate::placed(s, first, [5., 0., 1280., 800.]);
            });
        }),
    ];
    for (what, change) in changes {
        let mut rt = confirmed();
        change(&mut rt);
        // In the same frame, before anything was drawn again.
        let mut passed = true;
        rt.update(|s, tx| passed = s.allows("control", &leave(), tx));
        assert!(!passed, "{what}");
    }
}

/// A menu closes when a row of it is picked. The person can only press that
/// row again by opening the menu again, so that alone ends nothing.
#[test]
fn a_menus_row_is_pressed_again_from_the_menu_opened_again() {
    let mut rt = window();
    let menu = || {
        let item = Item::action("Leave", |s: &mut App, tx| {
            let passed = s.allows("control", &leave(), tx);
            s.gate_epoch -= std::time::Duration::from_secs(u64::from(passed) * 1000);
        });
        Opened::new("nowhere".into(), "Commands", vec![item])
    };
    let epoch = rt.state.gate_epoch;
    let pick = |rt: &mut Runtime<App>| {
        rt.update(|s, tx| menu().show(s, tx));
        settle(rt, 2);
        rt.update(|s, tx| crate::menu::pick(s, tx, 0));
        settle(rt, 2);
    };
    pick(&mut rt);
    assert_eq!(questions(&rt), ["Leave the account"]);
    answer(&mut rt, true);
    assert_eq!(rt.state.gate_epoch, epoch, "nothing passed yet");
    pick(&mut rt);
    assert_ne!(
        rt.state.gate_epoch, epoch,
        "the row passed when picked again"
    );
}

#[test]
fn another_window_becoming_active_ends_a_confirmation() {
    let (mut rt, b) = two_windows();
    rt.update(|s, _| *s.windows.get_mut(FIRST).gate = Gate::settled(crate::gate::now(s)));
    begin(&mut rt);
    assert!(!press(&mut rt, &leave()));
    answer(&mut rt, true);
    in_window(&mut rt, &b, |s, tx| crate::gate::focus(s, true, tx));
    assert!(!press(&mut rt, &leave()));
}

/// One press that marks several notices asks one question with their number,
/// and passes for exactly that list.
#[test]
fn a_press_for_many_notices_asks_once() {
    let mut rt = window();
    let mark = |rt: &mut Runtime<App>, ids: std::ops::Range<u64>| {
        let _ = crate::gate::take_authorized();
        rt.update(|s, tx| s.notice_actions(ids.map(Notice::Read).collect(), "mark-all", tx));
        settle(rt, 2);
        crate::gate::take_authorized().len()
    };
    assert_eq!(mark(&mut rt, 0..12), 0);
    assert_eq!(questions(&rt), ["Mark 12 notices as read"]);
    answer(&mut rt, true);
    assert_eq!(mark(&mut rt, 0..13), 0, "one came in: a new question");
    assert_eq!(questions(&rt)[1], "Mark 13 notices as read");
    answer(&mut rt, true);
    assert_eq!(mark(&mut rt, 0..13), 13);
    assert_eq!(questions(&rt).len(), 2);
}

/// Without a connection the computer can't be asked. Starting the service,
/// which brings the connection back, still works; anything else says why it
/// doesn't. It is the connection at the press that counts.
#[test]
fn without_a_connection_only_what_brings_it_back_goes_unasked() {
    let start = alfonso_core::stack::start_operation();
    let mut rt = window();
    assert!(
        !press(&mut rt, &start),
        "there is a connection to ask through"
    );
    assert_eq!(questions(&rt), ["Start CortexKit"]);

    let mut rt = window();
    rt.update(|s, _| {
        *s.data.link = alfonso_core::wire::Link::Unavailable("It isn\u{2019}t running.".into());
    });
    assert!(press(&mut rt, &start));
    assert!(!press(&mut rt, &leave()));
    assert_eq!(questions(&rt), Vec::<String>::new());
    assert_eq!(spoken(&rt), [UNAVAILABLE]);
}

/// One check in the whole app: a second press meanwhile changes nothing.
#[test]
fn a_press_while_the_computer_asks_says_so() {
    let mut rt = window();
    assert!(!press(&mut rt, &leave()));
    assert!(!press(&mut rt, &operation("backup.pause", "backups")));
    assert_eq!(questions(&rt), ["Leave the account"]);
    assert_eq!(spoken(&rt), [ALREADY_OPEN]);
    answer(&mut rt, true);
    assert!(press(&mut rt, &leave()));
}

/// What already verifies the person isn't asked about twice, and a window a
/// script drives asks nothing and lets nothing through.
#[test]
fn what_verifies_itself_or_only_looks_asks_nothing() {
    let mut rt = window();
    assert!(press(&mut rt, &operation("vault_card.allow", "card")));
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    assert!(!press(&mut rt, &leave()));
    assert_eq!(questions(&rt), Vec::<String>::new());
}

/// The person's own key has a physical code, and needs no question. Tests
/// that play no system may press keys without one; nothing that is built
/// for people may take such a key for the person's.
#[test]
fn a_key_without_a_code_counts_only_in_this_crates_tests() {
    let mut rt = window();
    rt.update(|s, tx| {
        assert_eq!(s.press_kind("control", tx), Press::Assistive);
        assert_eq!(s.key_press(tx), Press::Assistive);
        s.screen_reader.recorded = None;
        assert_eq!(s.press_kind("control", tx), Press::Direct);
    });
    let source = include_str!("../../screen_reader.rs");
    assert!(source.contains("const CODELESS_KEYS_COUNT: bool = cfg!(test);\n"));
    let guard = "#[cfg(not(test))]\nconst _: () = assert!(!CODELESS_KEYS_COUNT);";
    assert!(source.contains(guard), "the build no longer refuses it");
}

/// Only the code that opens the computer's check may tell a gate that the
/// person confirmed something. Any other caller would let a program's press
/// through unasked.
#[test]
fn only_the_check_confirms_a_press() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut folders = vec![root.join("src"), root.join("crates")];
    let mut callers = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                if name != "target" && !name.contains("tests") {
                    folders.push(path);
                }
                continue;
            }
            if !name.ends_with(".rs") || name.contains("tests") {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            // A module of tests in the same file comes last in it. A single
            // test can stand anywhere, and the code below it still counts.
            let code = source.split("\n#[cfg(test)]\nmod tests {").next().unwrap();
            let mut parts = code.split("\n#[cfg(test)]\n#[test]\n");
            let mut source = parts.next().unwrap().to_owned();
            for part in parts {
                source.push_str(part.split_once("\n}\n").map_or("", |(_, rest)| rest));
            }
            if source.contains(".confirm_assistive(") {
                let caller = path.strip_prefix(root).unwrap().display().to_string();
                callers.push(caller.replace('\\', "/"));
            }
        }
    }
    assert_eq!(callers, ["src/source/screen_reader.rs"]);
}
