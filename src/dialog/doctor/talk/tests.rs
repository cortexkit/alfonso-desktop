use std::cell::Cell;

use alfonso_core::gate::Gate;
use alfonso_core::panes::doctor::talk::{Button, SendState};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::dialog::{Dialog, SURFACE};
use crate::screen_tests::{click, pane_cells, rect_of, settle, window_of};

thread_local! {
    static ROWS_BUILT: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

pub(super) fn count_row(entry: &Entry) {
    ROWS_BUILT.with(|counts| {
        let (finished, live) = counts.get();
        if matches!(entry, Entry::Text { writing: true, .. }) {
            counts.set((finished, live + 1));
        } else {
            counts.set((finished + 1, live));
        }
    });
}

fn open(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| scenes::show(s, name));
    settle(&mut rt, 4);
    rt
}

fn wide(name: &str) -> Runtime<App> {
    open(name, (1400., 1000.))
}

fn admit_direct_presses(rt: &mut Runtime<App>) {
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
}

fn press(rt: &mut Runtime<App>, key: Key, shift: bool) {
    rt.key(KeyEvent {
        key,
        mods: Mods {
            shift,
            ..Mods::default()
        },
    });
    settle(rt, 2);
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|el| !el.exiting && el.focused)
        .and_then(|el| {
            if el.key.as_deref() == Some("input") {
                for field in [MESSAGE, "doctor-talk-key"] {
                    if el.path.split('/').any(|part| part == field) {
                        return Some(field.into());
                    }
                }
            }
            el.key
        })
}

fn type_in(rt: &mut Runtime<App>, control: Control, words: &str) {
    rt.update(|_, tx| tx.focus(key_for(control), false));
    settle(rt, 2);
    press(rt, Key::Text(words.into()), false);
}

fn tap(rt: &mut Runtime<App>, control: Control) {
    let key = key_for(control);
    let rect = rect_of(rt, &key).unwrap_or_else(|| panic!("missing {key}"));
    click(rt, rect);
    settle(rt, 2);
}

fn words(rt: &Runtime<App>, text: &str) -> bool {
    rt.elements().iter().any(|el| {
        !el.exiting
            && el.path.contains(SURFACE)
            && el.text.as_ref().is_some_and(|words| words.contains(text))
            && el.visible[2] > 0.
            && el.visible[3] > 0.
    })
}

fn send_log(rt: &mut Runtime<App>) -> Vec<alfonso_core::doctor::inputs::StdinLine> {
    let mut lines = Vec::new();
    rt.update(|s, _| lines = s.doctor_check.agent.take_recorded_inputs());
    lines
}

fn inputs(rt: &mut Runtime<App>) -> Vec<Value> {
    send_log(rt)
        .into_iter()
        .map(|line| serde_json::from_slice(line.as_bytes()).unwrap())
        .collect()
}

fn output(rt: &mut Runtime<App>, line: &str) {
    rt.update(|s, _| scenes::line(s, line));
    settle(rt, 3);
}

fn repair_ended(line: &str) -> bool {
    line.contains(r#""type":"command_end""#) && line.contains(r#""id":"repair-1""#)
}

fn draft(rt: &Runtime<App>) -> &str {
    &fields::active(&rt.state, crate::state::FIRST)
        .unwrap()
        .message
        .text
}

#[test]
fn doctor_talk_scenes_show_the_recorded_words_at_both_widths() {
    let expected = [
        "The doctor’s assistant isn’t set up yet",
        "Downloading… 12 of 48 MB",
        "The assistant needs a sign-in of its own",
        "Pi did not accept that API key.",
        "Before the talk starts",
        "The talk didn’t start. Nothing was sent.",
        "What is wrong with this computer?",
        "Running…",
        alfonso_core::panes::computer_check::waiting_with(
            "Waiting for you to verify it\u{2019}s you",
        ),
        "Done",
        "A final note after stop.",
        "The provider could not answer this question.",
        "The provider refused the rescue sign-in.",
        "The talk ended.",
        "What the check found",
        "The local check is complete.",
    ];
    assert_eq!(scenes::NAMES.len(), expected.len());
    for size in [(1400., 1000.), (900., 700.)] {
        for (&scene, expected) in scenes::NAMES.iter().zip(expected) {
            let rt = open(scene, size);
            assert!(
                words(&rt, expected),
                "{scene} at {size:?} is missing {expected}"
            );
            let talk = rect_of(&rt, "doctor-talk").unwrap();
            let foot = rect_of(&rt, "doctor-talk-box").unwrap();
            assert!(
                foot[1] + foot[3] <= talk[1] + talk[3] + 0.5,
                "{scene} lost its message box"
            );
        }
    }
}

#[test]
fn doctor_talk_look_only_press_sends_nothing() {
    let mut rt = wide("doctor-talk-setup");
    tap(&mut rt, Control::Setup);
    assert!(
        inputs(&mut rt).is_empty(),
        "a look-only setup press sent input"
    );
    assert!(words(&rt, "Set it up"));
}

#[test]
fn doctor_talk_writes_one_line_per_admitted_press() {
    let _ = crate::gate::take_authorized();
    let mut setup = wide("doctor-talk-setup");
    admit_direct_presses(&mut setup);
    tap(&mut setup, Control::Setup);
    assert_eq!(inputs(&mut setup), [json!({"type": "setup"})]);
    assert!(words(&setup, "Setting it up…"));

    let mut consent = wide("doctor-talk-consent");
    admit_direct_presses(&mut consent);
    tap(&mut consent, Control::Start);
    output(&mut consent, scenes::QUESTION.lines().nth(2).unwrap());
    type_in(&mut consent, Control::Message, "What happened?");
    press(&mut consent, Key::Enter, false);
    tap(&mut consent, Control::Stop);
    assert_eq!(
        inputs(&mut consent),
        [
            json!({"type": "consent", "accept": true}),
            json!({"type": "ask", "text": "What happened?"}),
            json!({"type": "stop"}),
        ]
    );
    let mut declined = wide("doctor-talk-consent");
    admit_direct_presses(&mut declined);
    tap(&mut declined, Control::Decline);
    assert_eq!(
        inputs(&mut declined),
        [json!({"type": "consent", "accept": false})]
    );
    assert_eq!(
        crate::gate::take_authorized()
            .into_iter()
            .map(|op| (op.kind, op.choice))
            .collect::<Vec<_>>(),
        [
            ("doctor.setup", "setup".into()),
            ("doctor.consent", "start".into()),
            ("doctor.ask", "What happened?".into()),
            ("doctor.stop", "stop".into()),
            ("doctor.consent", "not now".into()),
        ]
    );
}

#[test]
fn doctor_talk_held_question_returns_only_after_idle() {
    let mut rt = wide("doctor-talk-answering");
    admit_direct_presses(&mut rt);
    type_in(&mut rt, Control::Message, "First line");
    press(&mut rt, Key::Enter, true);
    press(&mut rt, Key::Text("Second line".into()), false);
    let _ = crate::gate::take_attempted();
    press(&mut rt, Key::Enter, false);
    assert!(
        crate::gate::take_attempted().is_empty(),
        "a held question reached the input gate"
    );
    assert!(
        inputs(&mut rt).is_empty(),
        "a held question left while an answer was running"
    );
    assert_eq!(draft(&rt), "First line\nSecond line");
    assert_eq!(
        rt.state
            .data
            .doctor_talk
            .as_ref()
            .unwrap()
            .composer(draft(&rt))
            .button,
        Button::Stop {
            next: SendState::Held
        }
    );
    output(&mut rt, &scenes::event(7, "idle", json!({"answer_id": 1})));
    tap(&mut rt, Control::Send);
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "ask", "text": "First line\nSecond line"})]
    );
    assert_eq!(draft(&rt), "");
}

#[test]
fn doctor_talk_retry_gap_keeps_the_next_question() {
    let mut rt = wide("doctor-talk-consent");
    admit_direct_presses(&mut rt);
    tap(&mut rt, Control::Start);
    output(&mut rt, scenes::ERROR.lines().nth(2).unwrap());
    type_in(&mut rt, Control::Message, "First");
    tap(&mut rt, Control::Send);
    let _ = inputs(&mut rt);
    for line in scenes::ERROR.lines().skip(3).take(2) {
        output(&mut rt, line);
    }
    assert!(words(&rt, "The provider could not answer this question."));
    type_in(&mut rt, Control::Message, "Next question");
    press(&mut rt, Key::Enter, false);
    assert_eq!(draft(&rt), "Next question");
    assert!(inputs(&mut rt).is_empty());
    output(&mut rt, scenes::ERROR.lines().nth(5).unwrap());
    press(&mut rt, Key::Enter, false);
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "ask", "text": "Next question"})]
    );
}

#[test]
fn doctor_talk_suggestion_fills_the_box_without_sending_and_escape_leaves_it() {
    let mut rt = wide("doctor-talk-ready");
    admit_direct_presses(&mut rt);
    tap(&mut rt, Control::Suggestion(0));
    assert_eq!(draft(&rt), "What is wrong with this computer?");
    assert!(inputs(&mut rt).is_empty());
    assert_eq!(focused(&rt).as_deref(), Some(MESSAGE));
    press(&mut rt, Key::Escape, false);
    assert_eq!(focused(&rt).as_deref(), Some(SURFACE));
    assert_eq!(draft(&rt), "What is wrong with this computer?");
    // The words stand unsent in the box, so closing asks first.
    press(&mut rt, Key::Escape, false);
    let discard = rect_of(&rt, crate::dialog::discard::DISCARD).expect("the question");
    click(&mut rt, discard);
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().dialog.is_none());
}

#[test]
fn doctor_talk_key_is_used_once_and_never_drawn_kept_logged_or_saved() {
    const SECRET: &str = "a-private-key-that-only-stdin-should-see";
    let dir = std::env::temp_dir().join(format!("alfonso-doctor-drafts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(alfonso_core::drafts::FILE);
    let before = "{}";
    std::fs::write(&file, before).unwrap();
    let mut rt = wide("doctor-talk-signin-refused");
    admit_direct_presses(&mut rt);
    rt.update(|s, _| *s.drafts = crate::drafts::DraftsFile::open(Some(&dir)));
    let log = alfonso_core::log::capture(|| {
        let _ = crate::gate::take_authorized();
        tap(&mut rt, Control::Provider(1));
        type_in(&mut rt, Control::Key, SECRET);
        assert_eq!(
            fields::active(&rt.state, crate::state::FIRST)
                .unwrap()
                .key
                .text,
            SECRET
        );
        assert!(
            !format!("{:?}", rt.elements()).contains(SECRET),
            "the drawing exposed the key"
        );
        rt.update(|s, tx| {
            // Inspect immediately after submission: a later sign-in transition
            // must not be what clears a successfully sent secret.
            fields::act(s, Control::UseKey, tx);
            assert!(
                fields::active(s, tx.window_key())
                    .unwrap()
                    .key
                    .text
                    .is_empty(),
                "the submitted key was kept in its field"
            );
        });
        settle(&mut rt, 3);
    });
    let held = send_log(&mut rt);
    assert_eq!(held.len(), 1, "one key must go to one stdin line");
    assert!(
        held[0]
            .as_bytes()
            .windows(SECRET.len())
            .any(|bytes| bytes == SECRET.as_bytes())
    );
    assert!(
        held[0]
            .as_bytes()
            .windows(b"\"provider\":\"openai\"".len())
            .any(|bytes| bytes == b"\"provider\":\"openai\"")
    );
    let operations = crate::gate::take_authorized();
    assert!(
        operations
            .iter()
            .any(|op| op.kind == "doctor.api_key" && op.choice == "openai")
    );
    assert!(
        !format!(
            "{held:?} {operations:?} {log:?} {:?} {:?}",
            rt.elements(),
            rt.state.data.doctor_talk
        )
        .contains(SECRET)
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    assert_eq!(rt.state.drafts.writes, 0);
    assert!(
        send_log(&mut rt).is_empty(),
        "the capture must not retain a second key line"
    );
    drop(held);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn doctor_talk_provider_and_card_changes_clear_the_key_without_clearing_refusal() {
    let mut rt = wide("doctor-talk-signin-refused");
    admit_direct_presses(&mut rt);
    assert!(
        fields::active(&rt.state, crate::state::FIRST)
            .unwrap()
            .provider
            .is_none()
    );
    assert!(rt.elements().iter().any(|el| {
        el.label
            .as_deref()
            .is_some_and(|label| label.contains("Choose the provider first"))
    }));
    tap(&mut rt, Control::Provider(0));
    type_in(
        &mut rt,
        Control::Key,
        "will be cleared when I change provider",
    );
    tap(&mut rt, Control::Provider(1));
    assert!(
        fields::active(&rt.state, crate::state::FIRST)
            .unwrap()
            .key
            .text
            .is_empty()
    );
    assert!(words(&rt, "Pi did not accept that API key."));
    type_in(&mut rt, Control::Key, "will be cleared when the card goes");
    output(&mut rt, scenes::SIGNIN.lines().nth(4).unwrap());
    let state = fields::active(&rt.state, crate::state::FIRST).unwrap();
    assert!(state.key.text.is_empty());
    assert!(state.provider.is_none());
    assert!(inputs(&mut rt).is_empty());
}

#[test]
fn doctor_talk_tab_moves_through_the_dialog_and_the_provider_row_is_one_stop() {
    for width in [1400., 900.] {
        let mut rt = open("doctor-talk-signin-refused", (width, 700.));
        admit_direct_presses(&mut rt);
        rt.update(|_, tx| tx.focus(key_for(Control::Copy), true));
        settle(&mut rt, 2);
        press(&mut rt, Key::Tab, false);
        assert_eq!(focused(&rt), Some(key_for(Control::Provider(0))));
        assert!(words(&rt, "Choose a provider"));
        press(&mut rt, Key::Right, false);
        assert_eq!(focused(&rt), Some(key_for(Control::Provider(1))));
        press(&mut rt, Key::Tab, false);
        assert_eq!(focused(&rt), Some(key_for(Control::Key)));
        press(&mut rt, Key::Text("temporary".into()), false);
        press(&mut rt, Key::Tab, false);
        assert_eq!(focused(&rt), Some(key_for(Control::UseKey)));
        press(&mut rt, Key::Tab, true);
        assert_eq!(focused(&rt), Some(key_for(Control::Key)));
        press(&mut rt, Key::Tab, true);
        assert_eq!(focused(&rt), Some(key_for(Control::Provider(1))));
        press(&mut rt, Key::Tab, true);
        assert_eq!(focused(&rt), Some(key_for(Control::Copy)));
        for _ in 0..12 {
            press(&mut rt, Key::Tab, true);
            assert!(
                rt.elements()
                    .iter()
                    .any(|el| el.focused && el.path.contains(SURFACE))
            );
        }
    }
}

#[test]
fn doctor_talk_preview_is_bounded_and_escape_restores_the_same_column() {
    let file = std::env::temp_dir().join(format!("alfonso-doctor-preview-{}", std::process::id()));
    std::fs::write(&file, "**not formatted** and not included").unwrap();
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| {
        scenes::open(s, "doctor-found");
        scenes::line(s, scenes::QUESTION.lines().next().unwrap());
        scenes::line(
            s,
            &scenes::event(
                2,
                "consent_needed",
                json!({
                    "text_path": file, "bytes": 17, "model": "fixture-model", "provider": "openai"
                }),
            ),
        );
    });
    settle(&mut rt, 4);
    let before = rt.state.data.doctor_talk.as_ref().unwrap().clone();
    admit_direct_presses(&mut rt);
    tap(&mut rt, Control::Preview);
    let waited = std::time::Instant::now();
    while !words(&rt, "**not formatted**") && waited.elapsed() < std::time::Duration::from_secs(2) {
        std::thread::sleep(std::time::Duration::from_millis(2));
        settle(&mut rt, 1);
    }
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Words(_))
    ));
    assert!(words(&rt, "**not formatted**"));
    assert!(!words(&rt, "not included"));
    assert!(inputs(&mut rt).is_empty());
    press(&mut rt, Key::Escape, false);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Doctor(_))
    ));
    assert_eq!(rt.state.data.doctor_talk.as_ref(), Some(&before));
    assert!(words(&rt, "Before the talk starts"));
    std::fs::remove_file(file).unwrap();
}

#[test]
fn doctor_talk_a_streamed_word_rebuilds_only_its_live_row_and_no_pane() {
    let mut rt = wide("doctor-talk-answering");
    output(
        &mut rt,
        &scenes::event(7, "reply_delta", json!({"answer_id": 1, "text": "Next"})),
    );
    assert!(words(&rt, "Next"));
    ROWS_BUILT.with(|counts| counts.set((0, 0)));
    let (built, cells) = pane_cells::panes_built(&mut rt, |rt| {
        output(
            rt,
            &scenes::event(8, "reply_delta", json!({"answer_id": 1, "text": " word"})),
        );
    });
    assert!(words(&rt, "Next word"));
    assert!(
        built.is_empty(),
        "the talk rebuilt panes behind its window: {built:?}"
    );
    assert_eq!(cells, ["Data::doctor_talk"]);
    let (finished, live) = ROWS_BUILT.with(Cell::get);
    assert!(live > 0, "no live row was counted");
    // Rune also builds fresh copies in debug builds to check kept regions.
    assert!(
        cfg!(debug_assertions) || finished == 0,
        "{finished} finished rows were built again"
    );
}

#[test]
fn doctor_talk_command_names_confirmation_until_the_computer_answers() {
    let mut rt = wide("doctor-talk-confirming");
    let command_label = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .filter_map(|el| el.label)
            .find(|label| label.starts_with("ck doctor --fix --json"))
            .unwrap()
    };
    let waiting = alfonso_core::panes::computer_check::waiting_with(
        "Waiting for you to verify it\u{2019}s you",
    );
    assert!(words(&rt, waiting));
    let spoken = alfonso_core::panes::computer_check::waiting_with(
        "Waiting for you to verify it\u{2019}s you. If you don’t see the prompt, look for it behind this window.",
    );
    assert!(command_label(&rt).ends_with(&format!(": {spoken}")));
    let lines: Vec<_> = scenes::QUESTION.lines().collect();
    output(&mut rt, lines[10]);
    assert!(!words(&rt, waiting));
    assert!(command_label(&rt).ends_with(": Running…"));
    for line in &lines[11..] {
        output(&mut rt, line);
        if repair_ended(line) {
            break;
        }
    }
    assert!(command_label(&rt).ends_with(": Done"));
}

#[test]
fn doctor_talk_signin_names_providers_in_the_chips_and_single_provider_line() {
    let multi = wide("doctor-talk-signin");
    assert!(words(&multi, "Anthropic"));
    assert!(words(&multi, "OpenAI"));
    assert!(!words(&multi, "anthropic"));
    assert!(!words(&multi, "openai"));

    let mut single = window_of((1400., 1000.));
    single.update(|s, _| {
        scenes::open(s, "doctor-found");
        scenes::line(s, scenes::SIGNIN.lines().next().unwrap());
        let mut signin: Value =
            serde_json::from_str(scenes::SIGNIN.lines().nth(1).unwrap()).unwrap();
        signin["api_key_providers"] = json!(["openai"]);
        scenes::line(s, &signin.to_string());
    });
    settle(&mut single, 4);
    assert!(words(&single, "Or give it an API key for OpenAI:"));
    assert!(rect_of(&single, &key_for(Control::Provider(0))).is_none());
}

#[test]
fn doctor_nested_fix_disables_check_and_offers_and_tab_skips_them() {
    let mut rt = wide("doctor-talk-confirming");
    let disabled = [
        super::super::CHECK.to_owned(),
        super::super::fix::offer_key("vault/index.stale"),
        super::super::fix::offer_key("vault/cache.bad"),
    ];
    let button = |rt: &Runtime<App>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|el| !el.exiting && el.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing button {key}"))
    };
    for key in &disabled {
        assert!(
            !button(&rt, key).focusable,
            "{key} is on during confirmation"
        );
    }
    let before = rt.state.doctor_check.recording_requests;
    for key in &disabled {
        let rect = rect_of(&rt, key).unwrap();
        click(&mut rt, rect);
        settle(&mut rt, 2);
    }
    assert_eq!(rt.state.doctor_check.recording_requests, before);
    assert!(rt.state.doctor_check.fix.recordings.is_empty());
    assert!(rt.state.doctor_check.fix.live_attempts == 0);
    assert!(
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Doctor(opened)) if opened.fix.steps.is_none())
    );
    for shift in [false, true] {
        for _ in 0..12 {
            press(&mut rt, Key::Tab, shift);
            let key = focused(&rt).expect("Tab should stay in the doctor's dialog");
            assert!(!disabled.contains(&key), "Tab focused disabled {key}");
        }
    }
    // An older ck sends no check after the fix, so other offers resume.
    for line in scenes::QUESTION
        .lines()
        .skip(10)
        .filter(|line| !line.contains(r#""phase":"after""#))
        .take(4)
    {
        output(&mut rt, line);
    }
    assert!(button(&rt, &disabled[0]).focusable);
    let offer = &disabled[2];
    assert!(button(&rt, offer).focusable);
    let rect = rect_of(&rt, offer).unwrap();
    click(&mut rt, rect);
    settle(&mut rt, 2);
    assert!(words(&rt, "What the fix does"));
    assert!(inputs(&mut rt).is_empty());
}

#[test]
fn doctor_nested_result_rebuilds_the_dialog_without_rebuilding_the_panes() {
    let mut rt = wide("doctor-talk-confirming");
    for line in scenes::QUESTION.lines().skip(10).take(2) {
        output(&mut rt, line);
    }
    let has_fixed_card = |rt: &Runtime<App>| {
        let key = super::super::findings::card_key("vault/index.stale");
        rt.elements().into_iter().any(|el| {
            !el.exiting
                && el.key.as_deref() == Some(&key)
                && el.label.as_deref().is_some_and(|label| {
                    label.contains("The index needs a refresh.") && label.contains("Fixed.")
                })
        })
    };
    assert!(!has_fixed_card(&rt));
    let (built, cells) = pane_cells::panes_built(&mut rt, |rt| {
        output(rt, scenes::QUESTION.lines().nth(12).unwrap());
    });
    assert!(has_fixed_card(&rt));
    assert!(
        built.is_empty(),
        "a fix result rebuilt panes behind its dialog: {built:?}"
    );
    assert_eq!(cells, ["Data::doctor"]);

    let mut lines = scenes::QUESTION.lines().skip(13).peekable();
    let (built, cells) = pane_cells::panes_built(&mut rt, |rt| {
        while lines.peek().is_some_and(|line| !repair_ended(line)) {
            output(rt, lines.next().unwrap());
        }
    });
    assert!(
        built.is_empty() && cells.is_empty(),
        "the unfinished check wrote {cells:?} and rebuilt {built:?}"
    );
    assert!(words(&rt, "3 things need attention"));
    let (built, mut cells) = pane_cells::panes_built(&mut rt, |rt| {
        output(rt, lines.next().unwrap());
    });
    assert!(words(&rt, "1 thing needs attention"));
    assert!(words(&rt, "The index is stale."));
    assert!(words(
        &rt,
        "The fix ran, but the check after it still finds this."
    ));
    assert!(
        built.is_empty(),
        "a completed check rebuilt panes behind its dialog: {built:?}"
    );
    cells.sort();
    assert_eq!(cells, ["Data::doctor", "Data::doctor_talk"]);

    let mut scene = wide("doctor-talk-answered");
    assert!(words(&scene, "1 thing needs attention"));
    assert!(words(
        &scene,
        "The fix ran, but the check after it still finds this."
    ));
    let rect = rect_of(&scene, super::super::CHECK).unwrap();
    click(&mut scene, rect);
    settle(&mut scene, 2);
    assert!(
        !words(
            &scene,
            "The fix ran, but the check after it still finds this."
        ),
        "Check again must clear the result"
    );
}
