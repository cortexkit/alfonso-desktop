use super::*;
use crate::screen_tests::click;
use alfonso_core::gate::Gate;

const LARGE: (f32, f32) = (1400., 1000.);

fn tap(rt: &mut Runtime<App>, id: &str) {
    let rect = rect_of(rt, id).unwrap_or_else(|| panic!("{id} not drawn"));
    click(rt, rect);
    settle(rt, 2);
}

fn admitted(name: &str) -> Runtime<App> {
    let mut rt = open(name, LARGE);
    rt.set_live_visible(true);
    rt.window_focus(true);
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        *s.windows.first_mut().window_active = true;
    });
    settle(&mut rt, 2);
    rt
}

fn count(rt: &Runtime<App>) -> usize {
    rt.state.doctor_check.fix.recordings.len()
}

#[test]
fn doctor_fix_scene_words_follow_the_stream() {
    let cases: &[(&str, &[&str])] = &[
        (
            "steps",
            &[
                "What the fix does",
                "1",
                "Reset the fixture state.",
                "Apply the fix",
                "Cancel",
                "This computer asks you to verify it\u{2019}s you.",
            ],
        ),
        (
            "steps-risky",
            &[
                "What the fix does",
                "vault marks this fix as risky.",
                "Hold to apply the fix",
            ],
        ),
        (
            "waiting",
            &[
                alfonso_core::panes::computer_check::waiting_with(
                    "Waiting for you to verify it\u{2019}s you.",
                ),
                "If you don’t see the prompt, look for it behind this window.",
                "Cancel",
            ],
        ),
        ("applying", &["Applying the fix…"]),
        (
            "fixed",
            &[
                "WHAT THE FIXES DID",
                "vault: The index needs a refresh.",
                "Fixed at 10:26. The module reported the fix was applied.",
                "vault: The fixture state needs repair.",
                "The module refused the fix.",
                "Fix it again",
                "WHAT THE DOCTOR FOUND",
                "1 thing needs attention",
            ],
        ),
        (
            "changed",
            &[
                "1 thing needs attention",
                "vault: The fixture state needs repair.",
                "The fix plan has changed since it was shown.",
            ],
        ),
        (
            "declined",
            &["Nothing was changed. You declined on this computer."],
        ),
        ("cancelled", &["Nothing was changed. You cancelled."]),
        (
            "gone",
            &[
                "vault: The cache could not be read.",
                "The finding is no longer present.",
                "vault: The index needs a refresh.",
                "The fix plan has changed since it was shown.",
            ],
        ),
        (
            "stopped",
            &["The fix stopped before it finished. Check again to see what changed."],
        ),
        (
            "back",
            &[
                "Your message to Stella is still in its chat. It can be sent now.",
                "Back to the chat",
            ],
        ),
    ];
    for &(scene, expected) in cases {
        let rt = open(&format!("doctor-fix-{scene}"), LARGE);
        for words_on_screen in expected {
            assert!(
                words(&rt, words_on_screen),
                "{scene}: {words_on_screen:?} is not on screen"
            );
        }
        if scene == "fixed" {
            let access = rt.accessibility_tree();
            for (key, expected) in [
                (
                    scenes::SAFE,
                    "vault: The index needs a refresh. Fixed at 10:26. The module reported the fix was applied.",
                ),
                (
                    scenes::RISKY,
                    "vault: The fixture state needs repair. The module refused the fix.",
                ),
            ] {
                let id = findings::card_key(key);
                let node = access
                    .nodes
                    .iter()
                    .find(|(_, node)| node.author_id() == Some(id.as_str()))
                    .unwrap();
                assert_eq!(node.1.label(), Some(expected));
            }
        }
        if scene == "changed" {
            let key = fix::offer_key(scenes::SAFE);
            assert!(
                rt.elements().iter().any(|el| {
                    el.key.as_deref() == Some(key.as_str())
                        && crate::screen_tests::offers(el, "Fix it")
                        && el.focusable
                        && !el.exiting
                }),
                "changed: the newest plan should be offered as Fix it"
            );
        }
        if scene == "gone" {
            assert!(!words(&rt, fix_rules::OUTCOMES_HEADING));
            for key in [scenes::MISSING, scenes::SAFE] {
                assert!(rect_of(&rt, &findings::card_key(key)).is_some());
                assert!(rect_of(&rt, &fix::offer_key(key)).is_none());
            }
        }
        assert_eq!(rt.state.doctor_check.fix.live_attempts, 0);
    }
}

#[test]
fn doctor_fix_progress_stays_in_one_line_and_speaks_the_whole_new_sentence() {
    let (mut rt, last, _) = long_repair();
    let key = format!("doctor-fix-progress-{}", scenes::SAFE);
    let count = format!("doctor-fix-count-{}", scenes::SAFE);
    let label_is = |rt: &Runtime<App>, sentence: &str| {
        rt.accessibility_tree().nodes.iter().any(|(_, node)| {
            node.author_id() == Some(key.as_str()) && node.label() == Some(sentence)
        })
    };
    wait_for(&mut rt, |rt| label_is(rt, scenes::REPAIR_PROGRESS));
    let [x, y, short_width, height] = rect_of(&rt, &key).unwrap();
    let count_width = rect_of(&rt, &count).unwrap()[2];
    assert!(words(&rt, "3 of 5"));

    replay_through(&mut rt, 7, false);
    wait_for(&mut rt, |rt| label_is(rt, &last));
    let [long_x, long_y, long_width, long_height] = rect_of(&rt, &key).unwrap();
    assert_eq!([long_x, long_y, long_height], [x, y, height]);
    assert!(long_width > short_width);
    assert_eq!(rect_of(&rt, &count).unwrap()[2], count_width);
    assert!(words(&rt, "5 of 5"));
    assert!(rt.accessibility_tree().nodes.iter().all(|(_, node)| {
        node.author_id() != Some(count.as_str()) && node.label() != Some("5 of 5")
    }));
}

#[test]
fn doctor_fix_result_draws_the_entire_600_character_sentence() {
    let (mut rt, _, result) = long_repair();
    assert_eq!(result.chars().count(), 600);
    replay_through(&mut rt, usize::MAX, true);
    let line = format!("Fixed at 10:26. {result}");
    wait_for(&mut rt, |rt| words(rt, &line));
    let key = format!("doctor-fixed-line-{}", scenes::SAFE);
    assert!(rect_of(&rt, &key).unwrap()[3] > 17., "the result must wrap");
    let card = findings::card_key(scenes::SAFE);
    let label = format!("Backup and Restore: Its database is damaged. {line}");
    assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
        node.author_id() == Some(card.as_str()) && node.label() == Some(label.as_str())
    }));
}

fn long_repair() -> (Runtime<App>, String, String) {
    let last =
        "Checking the new database and looking for each chat that could still be read. ".repeat(2);
    let result = format!("{}Done.", "Chats. ".repeat(85));
    let mut rt = window_of((900., 900.));
    rt.update(|s, _| scenes::show_long_repair(s, &last, &result));
    (rt, last, result)
}

fn replay_through(rt: &mut Runtime<App>, lines: usize, end: bool) {
    rt.update(|s, _| {
        s.doctor_check.fix.advance(lines, end);
        s.doctor_check.take(&mut s.data);
    });
}

#[track_caller]
fn wait_for(rt: &mut Runtime<App>, expected: impl Fn(&Runtime<App>) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !expected(rt) {
        assert!(
            std::time::Instant::now() < deadline,
            "repair line did not reach the expected state"
        );
        rt.frame(0.);
    }
}

#[test]
fn doctor_fix_still_there_shows_the_newest_finding_and_retry_without_green() {
    for size in [LARGE, (900., 700.)] {
        let rt = open("doctor-fix-still-there", size);
        for text in [
            "1 thing needs attention",
            "vault: The fixture state needs repair.",
            "The fix ran, but the check after it still finds this.",
        ] {
            assert!(words(&rt, text), "{size:?}: missing {text:?}");
        }
        assert!(!words(&rt, "Fixed at"));
        let key = fix::offer_key(scenes::SAFE);
        assert!(rt.elements().iter().any(|el| {
            el.key.as_deref() == Some(key.as_str())
                && el
                    .label
                    .as_deref()
                    .is_some_and(|label| label.starts_with("Fix it again: vault: "))
                && el.focusable
                && !el.exiting
        }));
        assert_eq!(rt.state.doctor_check.fix.live_attempts, 0);
    }
}

#[test]
fn doctor_fix_names_every_finding_in_the_kept_results_block() {
    fn check(rt: &Runtime<App>, scene: &str) {
        let Some(crate::dialog::Dialog::Doctor(opened)) = &*rt.state.windows.first().dialog else {
            panic!("{scene}: the doctor is not open");
        };
        let panel = projection(&rt.state, opened);
        let elements = rt.elements();
        let heading_at = |words| {
            elements
                .iter()
                .find(|el| !el.exiting && el.text.as_deref() == Some(words))
                .map(|el| el.rect[1])
        };
        if panel.retained.is_empty() {
            assert!(
                heading_at(fix_rules::OUTCOMES_HEADING).is_none(),
                "{scene}: an empty results block was drawn"
            );
            return;
        }
        let first = heading_at(fix_rules::OUTCOMES_HEADING).expect("kept results heading");
        let last = heading_at("WHAT THE DOCTOR FOUND").expect("new findings heading");
        let cards: Vec<_> = elements
            .iter()
            .filter(|el| {
                !el.exiting
                    && el.rect[1] > first
                    && el.rect[1] < last
                    && el
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("doctor-card-"))
            })
            .collect();
        assert_eq!(
            cards.len(),
            panel.retained.len(),
            "{scene}: wrong number of kept cards"
        );
        for item in panel.retained {
            let key = findings::card_key(&item.card.key);
            let card = cards
                .iter()
                .find(|el| el.key.as_deref() == Some(key.as_str()))
                .unwrap_or_else(|| panic!("{scene}: missing kept card for {key}"));
            let [x, y, w, h] = card.rect;
            let first_line = elements
                .iter()
                .filter(|el| {
                    !el.exiting
                        && el.path.contains(SURFACE)
                        && el.text.is_some()
                        && el.visible[2] > 0.
                        && el.visible[3] > 0.
                        && el.rect[0] >= x
                        && el.rect[0] < x + w
                        && el.rect[1] >= y
                        && el.rect[1] < y + h
                })
                .min_by(|a, b| a.rect[1].total_cmp(&b.rect[1]))
                .and_then(|el| el.text.as_deref());
            assert_eq!(
                first_line,
                Some(item.card.sentence.as_str()),
                "{scene}: kept card lacks its finding sentence: {key}"
            );
        }
    }

    for &scene in scenes::NAMES
        .iter()
        .filter(|name| name.starts_with("doctor-fix-"))
    {
        check(&open(scene, LARGE), scene);
    }
    let mut rt = window_of(LARGE);
    rt.update(|s, _| scenes::show_skip_without_an_attention_finding(s));
    settle(&mut rt, 4);
    check(&rt, "skipped finding not in attention");
}

#[test]
fn doctor_fix_apply_in_a_look_only_window_starts_nothing() {
    let mut rt = admitted("doctor-fix-steps");
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    tap(&mut rt, &fix::apply_key(scenes::SAFE));
    assert_eq!(
        count(&rt),
        0,
        "look-only Apply reached the recording starter"
    );
    assert_eq!(rt.state.doctor_check.fix.live_attempts, 0);
}

#[test]
fn doctor_fix_safe_press_starts_once_and_a_second_press_does_nothing() {
    let mut rt = admitted("doctor-fix-steps");
    assert_eq!(count(&rt), 0);
    let key = fix::apply_key(scenes::SAFE);
    tap(&mut rt, &key);
    assert_eq!(count(&rt), 1);
    assert!(!rt.state.doctor_check.fix.recordings[0].risky());
    assert!(
        rect_of(&rt, &key).is_none(),
        "Apply remained after starting the fix"
    );
    tap(&mut rt, &fix::offer_key(scenes::RISKY));
    tap(&mut rt, CHECK);
    assert_eq!(count(&rt), 1, "a press during a fix started another run");
    assert_eq!(
        rt.state.doctor_check.recording_requests, 1,
        "Check again ran during the fix"
    );
    let labels: Vec<_> = rt
        .accessibility_tree()
        .nodes
        .into_iter()
        .filter_map(|(_, node)| node.label().map(str::to_owned))
        .collect();
    assert!(
        labels
            .iter()
            .any(|label| label == fix_rules::CHECK_DISABLED)
    );
    assert!(
        labels
            .iter()
            .any(|label| label.starts_with("Fix it, disabled while a fix is running: "))
    );
}

#[test]
fn doctor_fix_risky_control_requires_a_completed_hold() {
    let mut rt = admitted("doctor-fix-steps-risky");
    let id = fix::apply_key(scenes::RISKY);
    let [x, y, w, h] = rect_of(&rt, &id).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    assert_eq!(
        count(&rt),
        0,
        "a risky fix started on button down without a hold"
    );
    assert!(rt.state.windows.first().holds.is_holding());
    rt.frame(0.6);
    rt.pointer_up(x, y);
    rt.frame(0.);
    rt.frame(1.49);
    assert_eq!(count(&rt), 0, "Return ran the fix before the deadline");
    rt.frame(0.02);
    assert_eq!(
        count(&rt),
        0,
        "releasing before the deadline sent a risky fix"
    );
    assert!(!rt.state.windows.first().holds.is_holding());

    rt.update(|_, tx| tx.focus(&id, true));
    settle(&mut rt, 2);
    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    rt.key(enter.clone());
    rt.frame(0.);
    assert_eq!(count(&rt), 0, "Return sent the risky fix without waiting");
    assert!(
        rt.state.windows.first().holds.is_holding(),
        "Return did not arm the risky hold"
    );
    rt.frame(3.1);
    rt.frame(0.01);
    assert_eq!(count(&rt), 1, "a completed hold did not start the fix");
    assert!(rt.state.doctor_check.fix.recordings[0].risky());
    rt.key_up(enter);
    rt.frame(0.);
}

#[test]
fn doctor_fix_assistive_apply_needs_two_activations_on_the_same_offer() {
    let mut rt = admitted("doctor-fix-steps-risky");
    let id = fix::apply_key(scenes::RISKY);
    assert!(rt.accessibility_action(&id, rune::accesskit::Action::Click, None));
    rt.frame(0.);
    assert_eq!(count(&rt), 0, "the first assistive activation sent a fix");
    let node = rt
        .accessibility_tree()
        .nodes
        .into_iter()
        .find(|(_, node)| node.author_id() == Some(id.as_str()))
        .unwrap()
        .1;
    assert_eq!(node.label(), Some("Press again to apply the fix"));
    assert!(rt.accessibility_action(&id, rune::accesskit::Action::Click, None));
    rt.frame(0.);
    assert_eq!(count(&rt), 1);
}

#[test]
fn doctor_fix_escape_closes_steps_then_window_and_can_cancel_waiting() {
    let mut rt = open("doctor-fix-steps", LARGE);
    press(&mut rt, Key::Escape, false);
    assert!(rt.state.windows.first().dialog.is_some());
    assert!(!words(&rt, "What the fix does"));
    press(&mut rt, Key::Escape, false);
    assert!(rt.state.windows.first().dialog.is_none());

    let mut rt = open("doctor-fix-waiting", LARGE);
    press(&mut rt, Key::Escape, false);
    assert!(rt.state.windows.first().dialog.is_some());
    assert_eq!(rt.state.doctor_check.fix.closed_stdin, 1);
    rt.update(|s, _| s.doctor_check.fix.advance(usize::MAX, true));
    settle(&mut rt, 2);
    assert!(words(&rt, "Nothing was changed. You cancelled."));
}

#[test]
fn doctor_fix_tab_reaches_the_steps_controls_without_leaving_the_dialog() {
    let mut rt = open("doctor-fix-steps", LARGE);
    let apply = fix::apply_key(scenes::SAFE);
    let cancel = fix::cancel_key(scenes::SAFE);
    rt.update(|_, tx| tx.focus(SURFACE, false));
    settle(&mut rt, 2);
    for key in [
        CHECK,
        CLOSE_BUTTON,
        &fix::offer_key(scenes::RISKY),
        &apply,
        &cancel,
        "doctor-fine",
        "doctor-not-checked",
        CHECK,
    ] {
        press(&mut rt, Key::Tab, false);
        key_focus(&rt, key);
    }
}

#[test]
fn a_doctor_fix_result_updates_only_the_dialog_and_returns_focus_to_the_card() {
    let mut rt = admitted("doctor-fix-steps");
    tap(&mut rt, &fix::apply_key(scenes::SAFE));
    let (built, cells) = pane_cells::panes_built(&mut rt, |rt| {
        rt.update(|s, _| s.doctor_check.fix.advance(3, false));
        settle(rt, 2);
    });
    assert!(words(
        &rt,
        alfonso_core::panes::computer_check::waiting_with(
            "Waiting for you to verify it\u{2019}s you."
        )
    ));
    assert!(
        built.is_empty(),
        "a fix line rebuilt panes behind the doctor: {built:?}"
    );
    assert!(cells.iter().any(|cell| cell == "Data::doctor"));
    rt.update(|s, _| s.doctor_check.fix.advance(usize::MAX, true));
    settle(&mut rt, 3);
    key_focus(&rt, &findings::card_key(scenes::SAFE));
    assert!(words(
        &rt,
        "Fixed at 10:26. The module reported the fix was applied."
    ));
    assert!(words(&rt, "The module refused the fix."));
    assert!(rect_of(&rt, &fix::offer_key(scenes::RISKY)).is_some());
}

#[test]
fn doctor_fix_back_to_the_chat_closes_the_window() {
    let mut rt = open("doctor-fix-back", LARGE);
    tap(&mut rt, fix::BACK_KEY);
    assert!(rt.state.windows.first().dialog.is_none());
}
