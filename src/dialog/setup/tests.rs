use alfonso_core::gate::Gate;
use alfonso_core::log;
use alfonso_core::stack::{self, Started};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::dialog::Dialog;
use crate::screen_tests::{click, keyboard_at, rect_of, settle, window_of};
use crate::ui::secret_words::field_key;

mod operator_prompt;
mod service_0_25_37;

const SIZE: (f32, f32) = (1400., 1000.);

fn open(name: &str) -> Runtime<App> {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| scenes::show(s, name));
    settle(&mut rt, 4);
    rt
}

fn with(scene: fn(&mut App)) -> Runtime<App> {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| scene(s));
    settle(&mut rt, 4);
    rt
}

fn admit(rt: &mut Runtime<App>) {
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
}

/// Whether `text` is drawn, in sight, in some element.
fn shows(rt: &Runtime<App>, text: &str) -> bool {
    rt.elements().iter().any(|el| {
        !el.exiting
            && el.text.as_ref().is_some_and(|words| words.contains(text))
            && el.visible[2] > 0.
            && el.visible[3] > 0.
    })
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    // Each tap is its own press, never the second click of a double
    // click: Rune counts clicks half a second apart as one run.
    settle(rt, 35);
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("missing {key}"));
    click(rt, rect);
    settle(rt, 3);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn inputs(rt: &mut Runtime<App>) -> Vec<Value> {
    let mut lines = Vec::new();
    rt.update(|s, _| lines = s.setup_run.take_inputs());
    lines
        .iter()
        .map(|line| serde_json::from_slice(line.as_bytes()).unwrap())
        .collect()
}

fn authorized() -> Vec<(&'static str, String, String)> {
    crate::gate::take_authorized()
        .into_iter()
        .map(|op| (op.kind, op.target, op.choice))
        .collect()
}

fn sheet_open(rt: &Runtime<App>) -> bool {
    matches!(
        &*rt.state.windows.get(crate::state::FIRST).dialog,
        Some(Dialog::Setup(_))
    )
}

/// Waits a few frames at most for the window to show `text`.
fn wait_for(rt: &mut Runtime<App>, text: &str) {
    for _ in 0..20 {
        if shows(rt, text) {
            return;
        }
        settle(rt, 1);
    }
    panic!("the window never showed {text:?}");
}

#[test]
fn setup_sheet_scenes_show_their_words() {
    let expected: &[(&str, &[&str])] = &[
        (
            "setup-plan",
            &[
                "Install CortexKit?",
                "CortexKit 0.17.10, 4 parts. About 545 MB to download.",
                "4 PARTS",
                "Would install",
                "Credential Vault",
            ],
        ),
        (
            "setup-computer",
            &["Your computers", "This is my first CortexKit computer"],
        ),
        (
            "setup-progress",
            &[
                "Setting up CortexKit",
                "Downloading, 0 B of 182 MB",
                "0 of 4 parts done.",
                "Waiting to install",
            ],
        ),
        ("setup-prompt", &["Verify it\u{2019}s you", "Touch ID"]),
        (
            "setup-search-models",
            &["Search by meaning", "about 1.2 GB"],
        ),
        ("setup-safety", &["Safety level", "Balanced"]),
        (
            "setup-words",
            &["Recovery words", "You can paste all 24 at once."],
        ),
        (
            "setup-words-again",
            &["That recovery key does not match", "couldn't be imported"],
        ),
        (
            "setup-choose",
            &["Choose modules", "Needed by Service Connections", "100 B"],
        ),
        ("setup-stopping", &["Stopping setup"]),
        ("setup-long", &["Setting up CortexKit"]),
        (
            "setup-live",
            &["21 PARTS", "14 of 21 parts done.", "Agent Coordination"],
        ),
        (
            "setup-headings",
            &[
                "Three things that only an administrator can allow",
                "1. Ask whether it's you",
                "2. Let Alfonso work",
                "3. Keep commands within their limits",
                "Do it now",
                "Not now",
            ],
        ),
        (
            "setup-update-first",
            &["Install CortexKit?", "Setup updates it to 0.8.0 first"],
        ),
        (
            "setup-update-first-failed",
            &[
                "Credential Vault wasn’t updated",
                "so nothing was changed. Check the network connection",
                "Try again",
            ],
        ),
        (
            "setup-protection-on",
            &["CortexKit is set up", "Settings protection is on: changes"],
        ),
        (
            "setup-protection-off",
            &[
                "CortexKit is set up",
                "Verify it's you · CortexKit can't ask whether it's you on this computer",
                "Settings protection is off. Nobody can be asked on this computer yet.",
            ],
        ),
        (
            "setup-unfinished",
            &[
                "CortexKit is set up",
                "NOT READY YET",
                "Verify it's you · CortexKit can't ask whether it's you",
                "Saved keys · Your Fonsos' commands can't use your saved keys.",
            ],
        ),
        (
            "setup-no-result",
            &[
                "Setup ended without a result",
                "Open the setup log to see how far it got.",
            ],
        ),
        (
            "setup-too-old",
            &["too old to set up from Alfonso", "ck setup"],
        ),
        (
            "setup-no-ck",
            &["Setup didn’t run", "isn’t on this computer"],
        ),
        (
            "setup-cant-start",
            &["Setup didn’t run", "couldn’t be started"],
        ),
        (
            "setup-full-install",
            &[
                "CortexKit is set up",
                "NOT READY YET",
                "CortexKit · Installed; the message hub isn't ready yet",
                "NEXT",
                "Recovery key · Not set up yet. In Alfonso, open Sign-ins & keys",
            ],
        ),
        (
            "setup-failed-part",
            &[
                "Context and Memory Manager wasn’t set up",
                "This part could not be installed. See the log, then try again.",
            ],
        ),
        (
            "setup-bad-args",
            &[
                "Setup didn’t run",
                "Those arguments aren't supported by the setup stream.",
            ],
        ),
        ("setup-bad-command", &["Nothing changed"]),
        ("setup-declined", &["Nothing changed"]),
        ("setup-leave-question", &["Nothing changed"]),
        (
            "setup-plan-changed",
            &[
                "Setup didn’t run",
                "The installation changed while the question was open.",
            ],
        ),
        (
            "setup-recovery-words",
            &["CortexKit is set up", "Recovery key: imported"],
        ),
        (
            "setup-search-unavailable",
            &["CortexKit is set up", "Join your other computers"],
        ),
        ("setup-stopped", &["Setup stopped", "Not installed"]),
        ("setup-stopped-recovery", &["Setup stopped"]),
    ];
    assert_eq!(expected.len(), scenes::SHEET.len());
    for ((scene, words), name) in expected.iter().zip(scenes::SHEET) {
        assert_eq!(
            scene, name,
            "the scenes and their words are listed in the same order"
        );
        let rt = open(scene);
        assert!(sheet_open(&rt), "{scene} opened no sheet");
        for word in *words {
            assert!(shows(&rt, word), "{scene} is missing {word:?}");
        }
    }
    // A part's row names it by its plain name alone: the module id setup
    // sends beside it is never drawn.
    let plan = open("setup-plan");
    for id in ["subconscious", "claustrum", "synapse"] {
        assert!(!shows(&plan, id), "setup-plan shows the module id {id:?}");
    }
}

#[test]
fn setup_start_passes_the_input_gate_once() {
    let _ = authorized();
    let mut rt = with(scenes::settings_setup);
    assert!(shows(&rt, "Add or remove modules") && shows(&rt, "Run setup again"));
    // A press the gate doesn't admit starts nothing.
    tap(
        &mut rt,
        crate::panes::settings::setup_button_key(Entry::RunAgain),
    );
    assert!(!sheet_open(&rt));
    assert_eq!(rt.state.setup_run.invocation, None);

    admit(&mut rt);
    let _ = authorized();
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout: scenes::FULL,
            lines: 3,
            exit: None,
        })
    });
    tap(
        &mut rt,
        crate::panes::settings::setup_button_key(Entry::RunAgain),
    );
    wait_for(&mut rt, "Install CortexKit?");
    assert_eq!(
        authorized(),
        [("setup.start", "run_again".to_owned(), String::new())]
    );
    assert_eq!(
        rt.state.setup_run.invocation.as_deref(),
        Some(&["setup".to_owned(), "--stream".to_owned()][..])
    );
    assert!(inputs(&mut rt).is_empty(), "starting setup answers nothing");
}

#[test]
fn closing_the_setup_sheet_drops_a_start_waiting_for_the_previous_child() {
    let _ = authorized();
    let mut rt = with(scenes::settings_setup);
    let control = crate::panes::settings::setup_button_key(Entry::RunAgain);
    admit(&mut rt);
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout: scenes::FULL,
            lines: usize::MAX,
            exit: None,
        });
    });
    tap(&mut rt, control);
    wait_for(&mut rt, rules::DONE);
    let previous = rt.state.data.setup.as_ref().unwrap().run;
    press(&mut rt, Key::Escape);
    assert!(!sheet_open(&rt));
    assert_eq!(authorized().len(), 1);

    admit(&mut rt);
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout: scenes::FULL,
            lines: 3,
            exit: None,
        });
    });
    tap(&mut rt, control);
    wait_for(&mut rt, "Still stopping the last setup run…");
    assert_eq!(
        authorized(),
        [("setup.start", "run_again".to_owned(), String::new())]
    );

    press(&mut rt, Key::Escape);
    assert!(!sheet_open(&rt));
    rt.update(|s, _| {
        s.setup_run
            .advance(&mut s.data, scenes::FULL, usize::MAX, usize::MAX, Some(0));
    });
    settle(&mut rt, 4);
    assert!(!sheet_open(&rt));
    assert_eq!(rt.state.data.setup.as_ref().unwrap().run, previous);
    assert!(authorized().is_empty());
}

/// Two windows show the same run. Closing it in one leaves the other on how
/// it ended, with its own way out.
#[test]
fn a_run_shown_in_two_windows_stays_in_one_while_the_other_closes() {
    use crate::screen_tests::window_draws::{in_window, two_windows};
    let (mut rt, b) = two_windows();
    rt.update(|s, _| scenes::show(s, "setup-progress"));
    in_window(&mut rt, &b, |s, tx| start(s, Entry::RunAgain, "", tx));
    advance(&mut rt, scenes::FULL, 18, usize::MAX, Some(0));
    settle(&mut rt, 3);
    let ended = |rt: &Runtime<App>| step(&rt.state) == Step::Done;
    assert!(ended(&rt));
    rt.update(crate::dialog::close);
    assert!(!sheet_open(&rt));
    assert!(ended(&rt), "the other window lost the run it shows");
    in_window(&mut rt, &b, |s, tx| act(s, Act::Close, "", tx));
    let window = *rt.state.windows.ids().last().unwrap();
    assert!(!shows_sheet(&rt.state, window));
    assert!(rt.state.data.setup.is_none(), "nobody shows it any more");
}

fn choose(stdout: &'static str) -> Runtime<App> {
    let _ = authorized();
    let mut rt = with(scenes::settings_setup);
    admit(&mut rt);
    let _ = authorized();
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout,
            lines: 2,
            exit: None,
        })
    });
    tap(
        &mut rt,
        crate::panes::settings::setup_button_key(Entry::Choose),
    );
    wait_for(&mut rt, "Choose modules");
    assert_eq!(
        authorized(),
        [("setup.start", "choose".to_owned(), String::new())]
    );
    assert!(inputs(&mut rt).is_empty());
    rt
}

fn advance(
    rt: &mut Runtime<App>,
    stdout: &'static str,
    from: usize,
    through: usize,
    exit: Option<i32>,
) {
    rt.update(|s, _| {
        s.setup_run
            .advance(&mut s.data, stdout, from, through, exit)
    });
}

#[test]
fn setup_add_or_remove_starts_choose_and_applies_a_mixed_plan() {
    const MIXED: &str = include_str!("../../../fixtures/ck-setup-stream-v1.1/choose-mixed.jsonl");
    let mut rt = choose(MIXED);
    assert_eq!(
        rt.state.setup_run.invocation.as_deref(),
        Some(
            &[
                "setup".to_owned(),
                "--stream".to_owned(),
                "--choose".to_owned()
            ][..]
        )
    );
    assert!(shows(&rt, "Agent Foundational Toolkit"));
    assert!(shows(&rt, "Context and Memory Manager"));
    // Setup starts the cursor on AFT; Down moves it to the next part.
    press(&mut rt, Key::Down);
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).unwrap().cursor,
        Some((Id::Number(1), 2))
    );
    tap(&mut rt, &draw::choice_key(2));
    tap(&mut rt, &draw::choice_key(1));
    tap(&mut rt, "setup-continue");
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "answer", "id": 1, "choices": [0, 2, 3, 4]})]
    );
    assert_eq!(
        authorized(),
        [("setup.answer", "1:1".into(), "Continue".into())]
    );

    advance(&mut rt, MIXED, 2, 4, None);
    wait_for(&mut rt, "Change modules?");
    for words in [
        "Add Context and Memory Manager (magic-context).",
        "Remove Agent Foundational Toolkit (aft).",
        "Data and settings of removed parts stay on this computer.",
        "Would remove",
        "Would install",
    ] {
        assert!(shows(&rt, words), "the plan did not show {words:?}");
    }
    tap(&mut rt, "setup-answer-0");
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "answer", "id": 2, "choice": 0})]
    );
    assert_eq!(
        authorized(),
        [("setup.answer", "1:2".into(), "Apply".into())]
    );

    advance(&mut rt, MIXED, 4, 10, None);
    wait_for(&mut rt, "Removed");
    advance(&mut rt, MIXED, 10, 12, None);
    wait_for(&mut rt, "Installed");
    advance(&mut rt, MIXED, 12, 19, Some(0));
    wait_for(&mut rt, rules::DONE);
    wait_for(
        &mut rt,
        "Data and settings for Agent Foundational Toolkit (aft) stay on this computer; adding it back picks them up.",
    );
    assert!(inputs(&mut rt).is_empty());
}

#[test]
fn setup_unchanged_checklist_shows_no_plan_or_confirmation() {
    const UNCHANGED: &str =
        include_str!("../../../fixtures/ck-setup-stream-v1.1/choose-unchanged.jsonl");
    let mut rt = choose(UNCHANGED);
    tap(&mut rt, "setup-continue");
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "answer", "id": 1, "choices": [0, 1, 3, 4]})]
    );
    advance(&mut rt, UNCHANGED, 2, 4, Some(0));
    wait_for(&mut rt, "Nothing changed");
    assert!(rect_of(&rt, "setup-answer-0").is_none());
    assert!(!shows(&rt, "PARTS"));
}

#[test]
fn setup_refused_checklist_shows_the_reason_and_accepts_a_new_answer() {
    const REFUSED: &str =
        include_str!("../../../fixtures/ck-setup-stream-v1.1/choose-refused.jsonl");
    const REASON: &str =
        "Your selection is missing required parts: Agents and Projects (entorhinal)";
    let mut rt = choose(REFUSED);
    // The app includes the required part. Play a refusal anyway to check
    // the UI when setup does not accept a submitted checklist.
    tap(&mut rt, &draw::choice_key(5));
    tap(&mut rt, "setup-continue");
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "answer", "id": 1, "choices": [0, 1, 2, 3, 4, 5]})]
    );
    assert_eq!(
        authorized(),
        [("setup.answer", "1:1".into(), "Continue".into())]
    );
    advance(&mut rt, REFUSED, 2, 4, None);
    wait_for(&mut rt, "Choose modules");
    wait_for(&mut rt, REASON);
    assert!(!shows(&rt, "Needed by Service Connections"));
    assert!(
        inputs(&mut rt).is_empty(),
        "the new question needs a fresh press"
    );

    press(&mut rt, Key::Escape);
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "answer", "id": 2, "choices": null})]
    );
    assert_eq!(
        authorized(),
        [("setup.answer", "1:2".into(), "Cancel setup".into())]
    );
    advance(&mut rt, REFUSED, 4, 6, Some(0));
    wait_for(&mut rt, "Nothing changed");
    assert!(!shows(&rt, REASON));
}

#[test]
fn setup_bad_checklist_answer_shows_the_reason_and_waits_for_a_correction() {
    const BAD: &str =
        include_str!("../../../fixtures/ck-setup-stream-v1.1/choose-bad-answer.jsonl");
    let mut rt = choose(BAD);
    tap(&mut rt, "setup-continue");
    assert_eq!(inputs(&mut rt).len(), 1);
    assert_eq!(authorized().len(), 1);
    advance(&mut rt, BAD, 2, 3, None);
    wait_for(
        &mut rt,
        "That command is not valid for the current setup step.",
    );
    wait_for(&mut rt, "Choose modules");
    assert!(
        inputs(&mut rt).is_empty(),
        "setup did not get another answer on its own"
    );
    tap(&mut rt, "setup-continue");
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "answer", "id": 1, "choices": [0, 1, 3, 4]})]
    );
    assert_eq!(
        authorized(),
        [("setup.answer", "1:1".into(), "Continue".into())]
    );
    advance(&mut rt, BAD, 3, 5, Some(0));
    wait_for(&mut rt, "Nothing changed");
}

#[test]
fn setup_stop_during_remove_uses_the_hold_and_shows_the_stopped_result() {
    const REMOVE: &str =
        include_str!("../../../fixtures/ck-setup-stream-v1.1/choose-stop-during-remove.jsonl");
    let mut rt = choose(REMOVE);
    tap(&mut rt, &draw::choice_key(1));
    tap(&mut rt, &draw::choice_key(3));
    tap(&mut rt, "setup-continue");
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "answer", "id": 1, "choices": [0, 4]})]
    );
    advance(&mut rt, REMOVE, 2, 4, None);
    wait_for(&mut rt, "Change modules?");
    wait_for(&mut rt, "Remove Usage Limits (insula).");
    wait_for(
        &mut rt,
        "Data and settings of removed parts stay on this computer.",
    );
    tap(&mut rt, "setup-answer-0");
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "answer", "id": 2, "choice": 0})]
    );
    advance(&mut rt, REMOVE, 4, 7, None);
    wait_for(&mut rt, "Removing program files");
    wait_for(&mut rt, alfonso_core::panes::setup::STOP);

    // Like a person's window, the held button must be visible and active.
    rt.set_live_visible(true);
    rt.window_focus(true);
    rt.update(|s, _| *s.windows.first_mut().window_active = true);
    settle(&mut rt, 2);
    admit(&mut rt);
    let _ = authorized();
    let [x, y, w, h] = rect_of(&rt, STOP_KEY).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    settle(&mut rt, 89);
    assert!(inputs(&mut rt).is_empty(), "less than 1.5 s stopped setup");
    settle(&mut rt, 10);
    assert_eq!(inputs(&mut rt), [json!({"type": "stop"})]);
    assert_eq!(authorized(), [("setup.stop", "1".into(), "stop".into())]);
    rt.pointer_up(x, y);
    rt.frame(0.);

    advance(&mut rt, REMOVE, 7, 8, None);
    wait_for(&mut rt, "Stopping setup");
    advance(&mut rt, REMOVE, 8, 9, Some(130));
    wait_for(&mut rt, "Setup stopped");
    assert!(
        !shows(&rt, "Removed"),
        "setup did not report a committed removal"
    );
    assert!(!shows(&rt, rules::DONE));
    assert!(inputs(&mut rt).is_empty());
}

#[test]
fn setup_answers_go_to_setups_input_once() {
    let mut rt = open("setup-computer");
    admit(&mut rt);
    let _ = authorized();
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "answer", "id": 2, "choice": 1})]
    );
    // The question has its answer: another Return sends nothing.
    press(&mut rt, Key::Enter);
    assert!(inputs(&mut rt).is_empty(), "a question was answered twice");
    assert_eq!(
        authorized(),
        [(
            "setup.answer",
            "1:2".to_owned(),
            "Add this computer to my other computers".to_owned()
        )]
    );
}

#[test]
fn setup_cancel_on_the_plan_sends_one_answer_and_closes_the_sheet() {
    let mut rt = open("setup-plan");
    admit(&mut rt);
    tap(&mut rt, "setup-answer-1");
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "answer", "id": 1, "choice": 1})]
    );
    assert!(!sheet_open(&rt), "Cancel takes one press");

    let mut rt = open("setup-plan");
    admit(&mut rt);
    press(&mut rt, Key::Escape);
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "answer", "id": 1, "choice": null})]
    );
    assert!(!sheet_open(&rt));
}

#[test]
fn setup_recovery_words_go_to_setups_input_and_never_to_the_log() {
    let mut rt = open("setup-words");
    let words: Vec<String> = (0..24).map(|i| format!("sentinelword{i:02}")).collect();
    let pasted = words.join(" ");
    let lines = log::capture(|| {
        rt.update(|_, tx| tx.focus(field_key(WORDS, 0), false));
        settle(&mut rt, 2);
        press(&mut rt, Key::Text(pasted.clone()));
        assert!(!rt.accessibility_json().to_string().contains("sentinelword"));
        assert!(!format!("{:?}", rt.elements()).contains("sentinelword"));
        // A press the gate refuses logs that it did nothing, and sends
        // nothing.
        press(&mut rt, Key::Enter);
        assert!(inputs(&mut rt).is_empty());
        admit(&mut rt);
        press(&mut rt, Key::Enter);
    });
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "secret", "id": 2, "words": pasted})]
    );
    assert!(
        lines.iter().any(|line| line.contains("did nothing")),
        "the refused press was logged"
    );
    assert!(
        lines.iter().all(|line| !line.contains("sentinelword")),
        "recovery words reached the log: {lines:?}"
    );
    let typed = match &*rt.state.windows.get(crate::state::FIRST).dialog {
        Some(Dialog::Setup(opened)) => opened.words.typed(),
        _ => panic!("the sheet closed"),
    };
    assert_eq!(typed, 0, "the fields kept the words");
}

/// Typed one after the other with Tab behind each, as a person does: the
/// first word needs no click, and after the last one Tab and Return send
/// them. Tab must not lead to the button that skips them all.
#[test]
fn recovery_words_typed_with_tab_after_each_are_sent() {
    let mut rt = open("setup-words");
    admit(&mut rt);
    let words: Vec<String> = (0..24).map(|i| format!("word{i:02}")).collect();
    for word in &words {
        press(&mut rt, Key::Text(word.clone()));
        press(&mut rt, Key::Tab);
    }
    press(&mut rt, Key::Enter);
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "secret", "id": 2, "words": words.join(" ")})]
    );
}

/// A word that isn't in the list is marked once the keyboard has left it,
/// and no longer once it is put right. The mark says no word aloud.
#[test]
fn a_mistyped_recovery_word_is_marked_once_it_is_typed() {
    let marked = |rt: &Runtime<App>, at: usize| {
        let label = format!("Word {}", at + 1);
        let nodes = rt.accessibility_tree().nodes;
        nodes
            .into_iter()
            .any(|(_, node)| node.label() == Some(label.as_str()) && node.invalid().is_some())
    };
    let mut rt = open("setup-words");
    admit(&mut rt);
    press(&mut rt, Key::Text("abandom".into()));
    assert!(!marked(&rt, 0), "it may still be unfinished");
    press(&mut rt, Key::Tab);
    assert!(marked(&rt, 0));
    press(&mut rt, Key::Text("ability".into()));
    press(&mut rt, Key::Tab);
    assert!(!marked(&rt, 1));
    rt.update(|s, tx| {
        let which = s.windows.id_of(tx.window_key());
        word_field(s, which, 0).text = "abandon".into();
    });
    settle(&mut rt, 2);
    assert!(!marked(&rt, 0));
}

/// With a word missing, Tab goes its ordinary way, and Return on Skip skips.
#[test]
fn tab_after_an_incomplete_set_of_words_reaches_skip() {
    let mut rt = open("setup-words");
    admit(&mut rt);
    rt.update(|_, tx| tx.focus(field_key(WORDS, 23), false));
    settle(&mut rt, 2);
    press(&mut rt, Key::Text("last".into()));
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard_at(&rt).as_deref(), Some("setup-skip"));
}

/// The words typed go only once the person says so: Escape and the button
/// ask, a held key answers nothing, and Escape on the question keeps them.
#[test]
fn typed_recovery_words_are_skipped_only_after_a_question() {
    use crate::dialog::discard::{DISCARD, KEEP};

    let question = alfonso_core::panes::discard::SKIP_WORDS.0;
    let mut rt = open("setup-words");
    admit(&mut rt);
    rt.update(|_, tx| tx.focus(field_key(WORDS, 0), false));
    settle(&mut rt, 2);
    press(&mut rt, Key::Text("harbour".into()));
    let field = keyboard_at(&rt);
    let typed = |rt: &Runtime<App>| {
        opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .words
            .typed()
    };

    press(&mut rt, Key::Escape);
    assert!(shows(&rt, question) && sheet_open(&rt));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(KEEP));
    let held = |rt: &mut Runtime<App>, key: Key| {
        let mods = Mods::default();
        for _ in 0..3 {
            let key = key.clone();
            rt.repeat_key(KeyEvent { key, mods });
            settle(rt, 1);
        }
    };
    held(&mut rt, Key::Escape);
    assert!(shows(&rt, question), "a held Escape answered");
    press(&mut rt, Key::Escape);
    assert!(!shows(&rt, question));
    assert_eq!((keyboard_at(&rt), typed(&rt)), (field, 1));

    rt.update(|_, tx| tx.focus("setup-skip", true));
    settle(&mut rt, 2);
    press(&mut rt, Key::Enter);
    held(&mut rt, Key::Enter);
    assert!(shows(&rt, question), "a held Return answered");
    press(&mut rt, Key::Enter);
    assert!(!shows(&rt, question));
    assert_eq!(typed(&rt), 1);
    assert!(inputs(&mut rt).is_empty());

    tap(&mut rt, "setup-skip");
    admit(&mut rt);
    tap(&mut rt, DISCARD);
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "secret", "id": 2, "words": null})]
    );
    assert_eq!(typed(&rt), 0);
}

#[test]
fn with_no_word_typed_one_escape_skips() {
    let mut rt = open("setup-words");
    admit(&mut rt);
    press(&mut rt, Key::Escape);
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "secret", "id": 2, "words": null})]
    );
}

#[test]
fn setup_stop_needs_a_hold_and_a_click_stops_nothing() {
    let mut rt = open("setup-progress");
    admit(&mut rt);
    tap(&mut rt, STOP_KEY);
    assert!(inputs(&mut rt).is_empty(), "a click stopped setup");
    assert!(shows(&rt, "Setting up CortexKit"));
}

/// What the gate lets through for Start CortexKit and for its Try again: one
/// operation that names both steps it covers.
fn start_and_open() -> (&'static str, String, String) {
    (
        "stack.start",
        "this computer".into(),
        "start, then open the installed Alfonso if this copy isn’t recognised".into(),
    )
}

#[test]
fn an_intentional_stop_offers_start_but_waits_for_the_person() {
    use crate::module_health::START_BUTTON;
    let _ = authorized();
    let mut rt = with(scenes::not_running);
    admit(&mut rt);
    rt.update(|s, _| {
        s.service.plays_starts = true;
        let recorded = include_bytes!("../../../fixtures/ck-stack-v1/status-offline.json");
        let status = stack::decode_status(recorded).unwrap();
        crate::source::stack::status_answered(&mut s.data, stack::Here::of_status(&status));
    });
    wait_for(&mut rt, "CortexKit is stopped");
    assert!(shows(&rt, stack::STOPPED_REASON));
    assert!(shows(&rt, stack::START));
    assert_eq!(rt.state.data.stack.start, stack::Start::None);
    assert!(authorized().is_empty());
    tap(&mut rt, START_BUTTON);
    wait_for(&mut rt, stack::STARTING_TITLE);
    assert_eq!(authorized(), [start_and_open()]);
}

#[test]
fn waiting_controls_recovery_start_while_the_service_has_not_answered() {
    use crate::module_health::{CANCEL_START, DOCTOR_BUTTON, START_BUTTON};

    let _ = authorized();
    let mut rt = with(scenes::not_running);
    admit(&mut rt);
    rt.update(|s, tx| {
        s.service.plays_starts = true;
        crate::ui::focus(tx, START_BUTTON);
    });
    settle(&mut rt, 3);
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        START_BUTTON,
        |rt| shows(rt, stack::STARTING_TITLE),
        |rt| {
            assert_eq!(authorized(), [start_and_open()]);
            let start = rect_of(rt, START_BUTTON).unwrap();
            let cancel = rect_of(rt, CANCEL_START).unwrap();
            assert!(cancel[1] > start[1] + start[3]);
            rt.update(|s, _| s.service.finish_start(&mut s.data, Started::Failed));
        },
        |rt| shows(rt, "CortexKit didn’t start"),
    );
    let unchanged = seen.while_waiting_at(&[DOCTOR_BUTTON, START_BUTTON, "no-link-reason"]);
    assert!(unchanged.is_empty(), "{unchanged:?}");
    assert_eq!(seen.focus_problem(), None);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(START_BUTTON))
    );
    assert!(authorized().is_empty());
}

#[test]
fn recovery_check_opens_the_doctor_without_moving_it_when_findings_arrive() {
    use crate::module_health::DOCTOR_BUTTON;
    use crate::source::doctor::Recording;

    let mut rt = with(scenes::not_running);
    let origin = rect_of(&rt, DOCTOR_BUTTON).expect("Check this computer");
    rt.update(|s, _| s.doctor_recording = Some((Recording::Manual, 0)));
    tap(&mut rt, DOCTOR_BUTTON);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::Doctor(_))
    ));
    assert_eq!(rt.state.doctor_check.recording_requests, 1);
    assert_ne!(keyboard_at(&rt).as_deref(), Some(DOCTOR_BUTTON));
    let bounds = |rt: &Runtime<App>| {
        [
            rect_of(rt, crate::dialog::SURFACE),
            rect_of(rt, crate::dialog::CLOSE_BUTTON),
            rect_of(rt, "doctor-check-again"),
        ]
    };
    let before = bounds(&rt);
    assert!(before.iter().all(Option::is_some));
    let finding = "Only 0.0 GB is free on the disk";
    assert!(!shows(&rt, finding));
    for _ in 0..36 {
        rt.frame(1. / 60.);
        assert_eq!(bounds(&rt), before);
    }
    rt.update(|s, _| {
        let report =
            include_str!("../../../fixtures/ck-doctor-stream-v1/check/findings.stdout.jsonl");
        for line in report.lines() {
            assert!(s.doctor_check.recorded_line(line.as_bytes()));
        }
    });
    wait_for(&mut rt, finding);
    assert_eq!(bounds(&rt), before);
    press(&mut rt, Key::Escape);
    assert_eq!(rect_of(&rt, DOCTOR_BUTTON), Some(origin));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(DOCTOR_BUTTON));
    assert_eq!(rt.state.doctor_check.live_attempts, 0);
}

#[test]
fn start_cortexkit_passes_the_input_gate_once_and_cancel_only_stops_waiting() {
    use crate::module_health::{CANCEL_START, START_BUTTON};
    let _ = authorized();
    let mut rt = with(scenes::not_running);
    assert!(shows(&rt, "CortexKit isn’t running"));
    assert!(shows(&rt, "Start CortexKit") && shows(&rt, "Check this computer"));
    tap(&mut rt, START_BUTTON);
    assert!(
        shows(&rt, "CortexKit isn’t running"),
        "an unadmitted press started"
    );
    assert!(authorized().is_empty());

    admit(&mut rt);
    rt.update(|s, _| s.service.plays_starts = true);
    tap(&mut rt, START_BUTTON);
    wait_for(&mut rt, "Starting CortexKit…");
    assert!(rect_of(&rt, START_BUTTON).is_some());
    let start = start_and_open();
    assert_eq!(authorized(), std::slice::from_ref(&start));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(START_BUTTON));
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(CANCEL_START));
    press(&mut rt, Key::Escape);
    wait_for(&mut rt, "CortexKit isn’t running");
    assert_eq!(keyboard_at(&rt).as_deref(), Some(START_BUTTON));
    assert!(authorized().is_empty(), "Cancel sends nothing");
    // A report for the start nobody waits for any more changes nothing.
    rt.update(|s, _| s.service.finish_start(&mut s.data, Started::Failed));
    settle(&mut rt, 2);
    assert!(shows(&rt, "CortexKit isn’t running"));

    tap(&mut rt, START_BUTTON);
    rt.update(|s, _| s.service.finish_start(&mut s.data, Started::Failed));
    wait_for(&mut rt, "CortexKit didn’t start");
    assert!(shows(&rt, stack::DIDNT_START_REASON));
    tap(&mut rt, START_BUTTON);
    wait_for(&mut rt, "Starting CortexKit…");
    // A start `ck` refused says it didn't start too, rather than putting
    // the notice back as if nothing was pressed. It never says the service
    // stopped again, since it never started, and `ck`'s own sentence goes
    // to the log, never on screen.
    let refused = stack::start_ended(REFUSAL, Some(2));
    rt.update(|s, _| s.service.finish_start(&mut s.data, refused));
    for _ in 0..20 {
        if rect_of(&rt, CANCEL_START).is_none() {
            break;
        }
        settle(&mut rt, 1);
    }
    assert!(rect_of(&rt, CANCEL_START).is_none());
    assert!(shows(&rt, "CortexKit didn’t start"));
    assert!(shows(&rt, "The doctor can find out why and fix it."));
    assert!(!shows(&rt, "stopped again"));
    assert!(!shows(&rt, "repair it") && !shows(&rt, "/example"));
    assert!(shows(&rt, "Open the doctor") && shows(&rt, "Try again"));
    tap(&mut rt, START_BUTTON);
    wait_for(&mut rt, "Starting CortexKit…");
    assert_eq!(authorized(), [start.clone(), start.clone(), start]);
}

/// Subconscious's recorded `ck stack start --json` that refused: the
/// daemon's service file is missing.
const REFUSAL: &[u8] = include_bytes!("../../../fixtures/ck-stack-v1/start-refusal.json");

#[test]
fn a_computer_with_nothing_set_up_is_never_offered_a_start() {
    use crate::module_health::START_BUTTON;
    let status = stack::decode_status(include_bytes!(
        "../../../fixtures/ck-stack-v1/status-not-set-up.json"
    ))
    .unwrap();
    let mut rt = with(crate::module_health::scenes::unavailable);
    rt.update(|s, _| {
        *s.data.stack = crate::source::stack::Read {
            here: stack::Here::of_status(&status),
            start: stack::Start::None,
        }
    });
    settle(&mut rt, 3);
    // The welcome takes the window in place of the usual page.
    assert!(rect_of(&rt, crate::module_health::welcome::WELCOME).is_some());
    assert!(!shows(&rt, "Start CortexKit") && !shows(&rt, "isn't running"));
    assert!(rect_of(&rt, START_BUTTON).is_none());
}

#[test]
fn not_running_notice_scenes_show_the_drawn_words() {
    let rt = with(scenes::starting);
    assert!(shows(&rt, "Starting CortexKit…") && shows(&rt, "Cancel"));
    let rt = with(scenes::didnt_start);
    assert!(shows(&rt, "CortexKit didn’t start") && shows(&rt, "Try again"));
    assert!(shows(&rt, "Open the doctor"));
    let rt = with(scenes::start_refused);
    assert!(shows(&rt, "CortexKit didn’t start") && shows(&rt, "Try again"));
    assert!(shows(&rt, "Open the doctor") && !shows(&rt, "stopped again"));
    let rt = with(scenes::not_set_up);
    assert!(!shows(&rt, "Start CortexKit"));
}

#[test]
fn setup_macos_too_old_shows_the_sentence_and_offers_no_try_again() {
    const MACOS_TOO_OLD: &str =
        include_str!("../../../fixtures/ck-setup-stream-v1/macos-too-old.jsonl");
    const SENTENCE: &str = "CortexKit needs macOS 15 or newer. This Mac has macOS 14.7. Update macOS in System Settings, General, Software Update, then run setup again.";
    for entry in [Entry::RunAgain, Entry::OperatorPrompt] {
        let mut rt = window_of(SIZE);
        rt.update(|s, _| {
            super::begin(
                s,
                s.windows.first_id(),
                entry,
                Some(Recording::Stream {
                    stdout: MACOS_TOO_OLD,
                    lines: usize::MAX,
                    exit: Some(2),
                }),
            );
        });
        settle(&mut rt, 6);
        assert!(sheet_open(&rt), "{entry:?} opened no sheet");
        assert!(shows(&rt, SENTENCE), "{entry:?} doesn't show ck's sentence");
        assert!(
            rect_of(&rt, "setup-try-again").is_none(),
            "{entry:?} offered Try again"
        );
        assert!(
            rect_of(&rt, "setup-close").is_some(),
            "{entry:?} has no Close"
        );
    }
}
