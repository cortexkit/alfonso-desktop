//! A shared permission whose removal on every computer the service ended
//! as failed, drawn by the window from the app's own list read: the
//! summary names this computer, the sentence about what is left stands
//! above the computers, which show from the start, and nothing offers a
//! removal. Each test only reads what is drawn, at the usual width and a
//! narrow one, unless it says which key or press it makes.

use super::*;
use crate::holder::pane_key;
use crate::panes::device_approvals::calls::{Calls, requests};
use crate::screen_tests::{click, settle, window_at_scale};
use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::panes::permissions::FAILED_ELSEWHERE;
use alfonso_core::wire::permissions::inventory;
use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};

/// The local Desktop's recorded read of a removal everywhere that ended as
/// failed: Cedar, this computer, and Juniper, which applied the grant.
const FAILED: &str = include_str!(
    "../../../fixtures/permissions-fleet-v1.6/served-list-kept-failed-local-desktop.json"
);

/// The same failure over five computers whose answers to the grant differ.
const MIXED: &str = include_str!(
    "../../../fixtures/permissions-fleet-v1.6/served-list-kept-failed-mixed-local-desktop.json"
);

/// What the folded and unfolded disclosure reads over this computer's list.
const SUMMARY: &str = "Removed on this computer.";

/// The usual window and a narrow one.
const SIZES: [(f32, f32); 2] = [(1280., 800.), (420., 800.)];

fn recording(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// A window `size` points big at `scale` showing the Permissions pane
/// alone over `reply` from `fixture`'s time, with requests recorded and
/// the pane holding the keyboard, drawn until the failure's summary shows.
fn failed_pane(fixture: &Value, reply: Value, size: (f32, f32), scale: f32) -> Runtime<App> {
    let now = fixture["now_ms"].as_i64().unwrap();
    let mut rt = window_at_scale(size, scale);
    rt.update(move |s, tx| {
        s.model.source = Source::Live;
        s.model.now = now;
        s.data.apply_permission_inventory(inventory(&reply));
        crate::pane_outside(s, Component::Permissions);
        s.computer_calls = Some(Calls::default());
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(2), false);
    });
    for _ in 0..90 {
        if count(&rt, SUMMARY) > 0 {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert_eq!(
        count(&rt, SUMMARY),
        1,
        "{size:?}: the summary is drawn once"
    );
    // One more frame, for a list that lays its rows out for the width its
    // first frame measured.
    settle(&mut rt, 2);
    rt
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// The drawn elements that read exactly `words`.
fn reading(rt: &Runtime<App>, words: &str) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .collect()
}

fn count(rt: &Runtime<App>, words: &str) -> usize {
    reading(rt, words).len()
}

/// Whether any drawn words or spoken label contain `part`.
fn mentions(rt: &Runtime<App>, part: &str) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && [&e.text, &e.label, &e.description]
                .into_iter()
                .any(|words| words.as_deref().is_some_and(|words| words.contains(part)))
    })
}

/// The identity of the first permission listed.
fn first(rt: &Runtime<App>) -> Identity {
    rt.state.data.permissions.inventory.as_ref().unwrap().grants[0]
        .identity()
        .unwrap()
}

/// The computer lines drawn, top to bottom.
fn computer_lines(rt: &Runtime<App>) -> Vec<ElementInfo> {
    let mut lines: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("permission-computer-2-"))
        })
        .collect();
    lines.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    lines
}

/// The words drawn inside `line`.
fn words_in(rt: &Runtime<App>, line: &ElementInfo) -> Vec<ElementInfo> {
    let within = format!("{}/", line.path);
    rt.elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.path.starts_with(&within)
                && e.text.as_deref().is_some_and(|t| !t.trim().is_empty())
        })
        .collect()
}

/// Nothing was sent and no review opened.
fn assert_nothing_done(rt: &Runtime<App>, what: &str) {
    assert!(requests(rt).is_empty(), "{what}: {:?}", requests(rt));
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "{what}: a dialog opened"
    );
}

#[test]
fn a_failed_removal_names_this_computer_and_shows_every_computer_from_the_start() {
    let fixture = recording(FAILED);
    for size in SIZES {
        let what = format!("{size:?}");
        let rt = failed_pane(&fixture, fixture["reply"].clone(), size, 1.);
        let id = first(&rt);
        let disclosure = element(&rt, &shared::disclosure_key(2, &id)).expect("the disclosure");
        assert_eq!(disclosure.role, "button", "{what}");
        assert!(disclosure.focusable, "{what}: a key reaches it");
        assert_eq!(
            disclosure.expanded,
            Some(true),
            "{what}: it starts unfolded"
        );
        assert_eq!(
            disclosure.label.as_deref(),
            Some("Removed on this computer., expanded"),
            "{what}"
        );
        // The first sentence is the summary, the rest the card's message,
        // each drawn once and whole.
        let summary = reading(&rt, SUMMARY);
        let message = reading(&rt, FAILED_ELSEWHERE);
        assert_eq!((summary.len(), message.len()), (1, 1), "{what}");
        assert!(!summary[0].text_cut && !message[0].text_cut, "{what}");
        assert!(!mentions(&rt, "Removed on this computer. Its"), "{what}");
        // The message stands under the summary and above the computers.
        let lines = computer_lines(&rt);
        assert_eq!(lines.len(), 2, "{what}: both computers show");
        assert!(summary[0].rect[1] < message[0].rect[1], "{what}");
        assert!(
            message[0].rect[1] + message[0].rect[3] <= lines[0].rect[1] + 0.5,
            "{what}: the message is above the computers"
        );
        // A screen reader hears the message as the card's state.
        let card = rt.elements().into_iter().find(|e| {
            !e.exiting && e.role == "listitem" && e.description.as_deref() == Some(FAILED_ELSEWHERE)
        });
        assert!(card.is_some(), "{what}: the row says the message");
        // Each computer's own answer to the grant, whole. The machine ids'
        // starts, which tell the two apart, are left out here.
        let named = |line: &ElementInfo| -> Vec<String> {
            words_in(&rt, line)
                .iter()
                .filter_map(|e| e.text.clone())
                .filter(|words| !words.starts_with("0000000"))
                .collect()
        };
        assert_eq!(
            named(&lines[0]),
            ["Cedar \u{b7} This computer", "Removed"],
            "{what}"
        );
        let juniper = named(&lines[1]);
        assert_eq!(&juniper[..2], ["Juniper", "Applied"], "{what}");
        assert!(
            juniper[2].starts_with("Answered at "),
            "{what}: {juniper:?}"
        );
        for line in &lines {
            for e in words_in(&rt, line) {
                assert!(!e.text_cut, "{what}: {:?} is cut short", e.text);
            }
        }
        // Nothing is pending or offered.
        for part in [
            "Revoke pending",
            "Revoking",
            "hasn\u{2019}t confirmed",
            "Removed on both",
            "Removal hasn\u{2019}t been confirmed",
        ] {
            assert!(!mentions(&rt, part), "{what}: {part:?} is shown");
        }
        assert!(
            !rt.elements().iter().any(|e| !e.exiting
                && (e.label.as_deref() == Some("Revoke\u{2026}")
                    || e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("permission-revoke-")))),
            "{what}: no removal is offered"
        );
        assert_nothing_done(&rt, &what);
    }
}

#[test]
fn each_computer_of_a_failed_removal_shows_its_own_answer_to_the_grant() {
    let fixture = recording(MIXED);
    for size in SIZES {
        let what = format!("{size:?}");
        let rt = failed_pane(&fixture, fixture["reply"].clone(), size, 1.);
        let answers: Vec<String> = computer_lines(&rt)
            .iter()
            .map(|line| {
                words_in(&rt, line)
                    .iter()
                    .filter_map(|e| e.text.clone())
                    .filter(|words| !words.starts_with("0000000"))
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .collect();
        assert_eq!(answers.len(), 5, "{what}: {answers:?}");
        let expected = [
            ("Cedar \u{b7} This computer | Removed", false),
            ("Juniper | Expired", true),
            ("Birch | Superseded", true),
            ("Maple | Applied", true),
            ("Alder | No confirmation yet", false),
        ];
        for (answer, (start, timed)) in answers.iter().zip(expected) {
            assert!(answer.starts_with(start), "{what}: {answer:?}");
            assert_eq!(answer.contains("Answered at "), timed, "{what}: {answer:?}");
        }
        assert_nothing_done(&rt, &what);
    }
}

#[test]
fn the_failed_card_folds_and_unfolds_by_key_pointer_and_its_own_focus() {
    let fixture = recording(FAILED);
    let mut rt = failed_pane(&fixture, fixture["reply"].clone(), SIZES[0], 1.);
    let id = first(&rt);
    let disclosure = shared::disclosure_key(2, &id);
    let expanded = |rt: &Runtime<App>| element(rt, &disclosure).unwrap().expanded;
    // The arrows reach the card; Enter folds what started unfolded.
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(expanded(&rt), Some(false));
    assert!(computer_lines(&rt).is_empty());
    assert_eq!(
        element(&rt, &disclosure).unwrap().label.as_deref(),
        Some("Removed on this computer., collapsed")
    );
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(expanded(&rt), Some(true));
    assert_eq!(computer_lines(&rt).len(), 2);
    // The pointer folds and unfolds it.
    let rect = element(&rt, &disclosure).unwrap().rect;
    click(&mut rt, rect);
    assert_eq!(expanded(&rt), Some(false));
    click(&mut rt, rect);
    assert_eq!(expanded(&rt), Some(true));
    // Focused itself, it takes Enter and Space.
    let key = disclosure.clone();
    rt.update(move |_, tx| tx.focus(key, false));
    rt.frame(0.);
    assert!(element(&rt, &disclosure).unwrap().focused);
    press(&mut rt, Key::Enter);
    assert_eq!(expanded(&rt), Some(false));
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(expanded(&rt), Some(true));
    // The removal keys open nothing and send nothing.
    let pane = pane_key(2);
    rt.update(move |_, tx| tx.focus(pane, false));
    rt.frame(0.);
    for key in [Key::Text("x".into()), Key::Delete, Key::Backspace] {
        press(&mut rt, key);
    }
    assert_nothing_done(&rt, "after the keys");
}

#[test]
fn an_ordinary_permission_beside_a_failure_keeps_its_revoke() {
    let fixture = recording(FAILED);
    let mut reply = fixture["reply"].clone();
    reply["modules"][0]["grants"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id": "notes", "module": "plexus",
            "holder": {"kind": "agent", "agent_id": "agent-alf"},
            "subject_label": "Notes", "scope_label": "read your notes",
            "granted_at_ms": 1_000_000,
        }));
    let rt = failed_pane(&fixture, reply, SIZES[0], 1.);
    let revoke: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("permission-revoke-2-"))
        })
        .collect();
    assert_eq!(
        revoke.len(),
        1,
        "only the ordinary permission offers Revoke"
    );
    assert_eq!(revoke[0].role, "button");
    assert_eq!(revoke[0].label.as_deref(), Some("Revoke"));
    assert!(!mentions(&rt, "Revoke\u{2026}"));
    assert_nothing_done(&rt, "beside an ordinary permission");
}

/// Writes the failed card as this computer's list shows it, at the usual
/// width and a narrow one, at twice as many pixels as points, into the
/// folder `PERMISSION_CAPTURE` names, as `failed-<width>.png`. Nothing is
/// pressed.
#[test]
#[ignore = "writes PNGs and needs an off-screen GPU"]
fn capture_the_failed_card() {
    use rune::render::write_png;

    const SCALE: f32 = 2.;
    let folder = std::path::PathBuf::from(
        std::env::var_os("PERMISSION_CAPTURE").expect("set PERMISSION_CAPTURE"),
    );
    std::fs::create_dir_all(&folder).unwrap();
    let fixture = recording(FAILED);
    for (width, height) in SIZES {
        let mut rt = failed_pane(&fixture, fixture["reply"].clone(), (width, height), SCALE);
        rt.pointer_leave();
        settle(&mut rt, 4);
        let (pixels_w, pixels_h) = (
            (width * SCALE).round() as u32,
            (height * SCALE).round() as u32,
        );
        let pixels = crate::screen_tests::gpu::Pictures::sized(pixels_w, pixels_h).capture(&mut rt);
        write_png(
            &folder.join(format!("failed-{}.png", width.round() as u32)),
            pixels_w,
            pixels_h,
            &pixels,
        )
        .unwrap();
        assert_nothing_done(&rt, "while capturing");
    }
}
