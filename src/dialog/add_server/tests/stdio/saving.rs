//! Save program: what the review shows, the one plan and the one apply a
//! press sends, and what each stop leaves.

use alfonso_core::panes::catalog::add_server::stdio::install::CHOOSE_WHO;
use alfonso_core::panes::persona_config::SAVING;
use alfonso_core::panes::settings::safety;

use super::*;

fn entry() -> Value {
    json!({ "access": "folders_internet", "command": "notes-index" })
}

fn passed() -> Vec<alfonso_core::gate::Operation> {
    crate::gate::take_authorized()
}

#[test]
fn one_press_asks_for_one_plan_and_applies_it_once() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = filled();
        passed();
        to_review(&mut rt, by);
        assert_eq!(
            focused(&rt).as_deref(),
            Some(keys::BACK),
            "{by:?}: a second Return only goes back"
        );
        assert!(shows(&rt, words::REVIEW_TITLE), "{by:?}");
        assert!(shows(&rt, "notes-index"), "{by:?}: the program");
        assert!(shows(&rt, choices::TEMPORARY_FOLDER), "{by:?}: no folder");
        assert!(
            shows(&rt, choices::title(Access::FoldersInternet)),
            "{by:?}"
        );
        assert!(shows(&rt, choices::NO_BROWSER), "{by:?}");
        assert!(shows(&rt, save::ASKS), "{by:?}: approval is on here");
        assert!(element(&rt, keys::CHANGE_SANDBOX).is_none(), "{by:?}");
        only_read(&rt);
        assert_eq!(sent_so_far(&rt), Sent::default());

        let reads = counts(&rt);
        by.press(&mut rt, keys::SAVE_PROGRAM);
        settle(&mut rt);
        assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 0), "{by:?}");
        assert_eq!(planned_edit(&rt), (format!("/servers/{SLUG}"), entry()));
        assert!(
            settings_calls(&rt).iter().any(|call| matches!(
                call,
                Settings::UndoPlan { bases, .. }
                    if *bases == [("mcp-stdio-adapter".to_owned(), 7)].into()
            )),
            "{by:?}: against the settings the form read"
        );
        let gate = passed();
        assert_eq!(gate.len(), 1, "{by:?}: {gate:?}");
        assert_eq!(gate[0].kind, save::SAVE);
        assert!(shows(&rt, SAVING), "{by:?}");
        assert!(element(&rt, keys::BACK).is_none(), "{by:?}: a write is out");
        // Another press while it is out sends nothing.
        rt.frame(1.);
        by.press(&mut rt, keys::SAVE_PROGRAM);
        settle(&mut rt);
        assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 0), "{by:?}");

        let plan = exact_plan(&rt);
        answer_plan(&mut rt, plan);
        assert_eq!(sent_so_far(&rt), writes(0, 1, 1, 0), "{by:?}");
        assert!(shows(&rt, safety::waiting()), "{by:?}: it asks");
        assert_eq!(counts(&rt), reads, "{by:?}: nothing was read meanwhile");
        answer_apply(&mut rt, Answer::Applied(8));
        assert_eq!(shown(&rt), Some(Stdio::Install), "{by:?}");
        assert!(shows(&rt, CHOOSE_WHO), "{by:?}");
        assert_eq!(
            sent_so_far(&rt),
            writes(0, 1, 1, 0),
            "{by:?}: nothing more is written"
        );
        assert!(passed().is_empty(), "{by:?}: one press, one operation");
    }
}

/// The review names a computer's check only where approval is known to be on,
/// and an apply that asks nothing never says that it does.
#[test]
fn where_approval_is_off_nothing_says_that_this_computer_asks() {
    let mut rt = program_window();
    open(&mut rt);
    settle(&mut rt);
    answer_list(&mut rt, RECORDED);
    answer_settings(&mut rt, Some(show_of(&[])));
    answer(&mut rt, "connections.overview", overview(Vec::new()));
    type_into(&mut rt, keys::PROGRAM_NAME, "Notes index");
    type_into(&mut rt, keys::PROGRAM, "notes-index");
    to_review(&mut rt, By::Pointer);
    assert!(shows(&rt, save::NEXT), "not known yet");
    assert!(!shows(&rt, save::ASKS));
    answer_status(&mut rt, Some("unstamped"));
    assert!(shows(&rt, save::NEXT));
    press(&mut rt, keys::SAVE_PROGRAM);
    let mut plan = plan_for(&planned_edit(&rt).1);
    plan.unstamped = true;
    answer_plan(&mut rt, Planned::Plans(vec![plan]));
    assert_eq!(sent_so_far(&rt), writes(0, 1, 1, 0));
    assert!(shows(&rt, SAVING));
    assert!(!shows(&rt, safety::waiting()));
}

#[test]
fn a_plan_of_anything_else_is_discarded_and_never_applied() {
    let more = {
        let mut entry = entry();
        entry["disabled"] = json!(true);
        plan_for(&entry)
    };
    let other = plan_for(&json!({ "access": "full", "command": "notes-index" }));
    let refused =
        {
            let mut plan = plan_for(&entry());
            plan.refusals
            .push(serde_json::from_value(json!({
                "module_id": "mcp-stdio-adapter", "path": "/servers", "code": "x", "message": "x",
            })).unwrap());
            plan
        };
    for (case, plan, said) in [
        ("one more member", more, Some(save::MISMATCH)),
        ("another sandbox", other, Some(save::MISMATCH)),
        ("a refusal", refused, None),
    ] {
        let mut rt = reviewed(By::Pointer);
        press(&mut rt, keys::SAVE_PROGRAM);
        answer_plan(&mut rt, Planned::Plans(vec![plan]));
        assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 1), "{case}");
        assert_eq!(shown(&rt), Some(Stdio::Review), "{case}");
        if let Some(said) = said {
            assert!(shows(&rt, said), "{case}");
        }
    }
}

/// Each stop leaves the review with its words and everything the person
/// filled in, and sends nothing more until the next press.
#[test]
fn each_stop_keeps_everything_and_the_next_press_starts_over() {
    enum At {
        Plan(Planned),
        Apply(Answer),
    }
    let cases = [
        (At::Plan(Planned::Lost), save::NOT_SAVED, writes(0, 1, 0, 0)),
        (
            At::Plan(Planned::Changed),
            save::CHANGED,
            writes(0, 1, 0, 0),
        ),
        (
            At::Apply(Answer::Declined),
            save::DECLINED,
            writes(0, 1, 1, 1),
        ),
        (
            At::Apply(Answer::Changed),
            save::CHANGED,
            writes(0, 1, 1, 1),
        ),
    ];
    for (at, said, sent) in cases {
        let mut rt = reviewed(By::Pointer);
        let before = counts(&rt);
        press(&mut rt, keys::SAVE_PROGRAM);
        match at {
            At::Plan(answer) => answer_plan(&mut rt, answer),
            At::Apply(answer) => {
                let plan = exact_plan(&rt);
                answer_plan(&mut rt, plan);
                answer_apply(&mut rt, answer);
            }
        }
        assert_eq!(sent_so_far(&rt), sent, "{said}");
        assert_eq!(shown(&rt), Some(Stdio::Review), "{said}");
        assert!(shows(&rt, said));
        assert_eq!(program(&rt).form.name(), "Notes index", "{said}");
        // Changed settings are read again before the person may press; after
        // every other stop nothing is read.
        let changed = said == save::CHANGED;
        assert_eq!(
            counts(&rt),
            [
                before[0],
                before[1] + usize::from(changed),
                before[2],
                before[3]
            ],
            "{said}"
        );
        if changed {
            assert!(!enabled(&rt, keys::SAVE_PROGRAM), "{said}: read first");
            answer_settings(&mut rt, Some(show_of(&["other"])));
        }
        assert!(enabled(&rt, keys::SAVE_PROGRAM), "{said}");
        for _ in 0..30 {
            rt.frame(1. / 60.);
        }
        assert_eq!(sent_so_far(&rt), sent, "{said}: nothing goes by itself");
        rt.frame(1.);
        press(&mut rt, keys::SAVE_PROGRAM);
        assert_eq!(
            sent_so_far(&rt).plans,
            sent.plans + 1,
            "{said}: a fresh press plans anew"
        );
        assert!(!shows(&rt, said));
    }
}

/// Once the settings changed, the name may be another server's.
#[test]
fn changed_settings_that_hold_the_name_keep_save_off() {
    let mut rt = reviewed(By::Pointer);
    press(&mut rt, keys::SAVE_PROGRAM);
    answer_plan(&mut rt, Planned::Changed);
    answer_settings(&mut rt, Some(show_of(&[SLUG])));
    assert!(shows(&rt, NAME_IN_USE));
    assert!(!enabled(&rt, keys::SAVE_PROGRAM));
    press(&mut rt, keys::BACK);
    settle(&mut rt);
    assert_eq!(shown(&rt), Some(Stdio::Form));
    assert_eq!(program(&rt).form.program(), "notes-index");
    assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 0));
}

#[test]
fn a_sandbox_that_goes_away_on_the_review_keeps_save_off() {
    let mut rt = reviewed(By::Pointer);
    assert!(enabled(&rt, keys::SAVE_PROGRAM));
    rt.update(|s, _| reads::changed_for_test(s));
    settle(&mut rt);
    answer_list(&mut rt, NO_SANDBOX);
    assert!(!enabled(&rt, keys::SAVE_PROGRAM));
    press(&mut rt, keys::SAVE_PROGRAM);
    assert_eq!(
        program(&rt).form.sandbox().picked(),
        Some(Access::FoldersInternet),
        "the pick is the person's to change"
    );
    assert!(
        !shows(&rt, choices::NO_BROWSER),
        "it holds nothing back now"
    );
    rt.update(|s, _| reads::changed_for_test(s));
    settle(&mut rt);
    answer(&mut rt, LIST, lost());
    assert!(shows(&rt, choices::UNCHECKED));
    assert!(!enabled(&rt, keys::SAVE_PROGRAM));
    press(&mut rt, keys::TRY_SANDBOXES);
    settle(&mut rt);
    answer_list(&mut rt, RECORDED);
    assert!(enabled(&rt, keys::SAVE_PROGRAM));
    assert_eq!(sent_so_far(&rt), Sent::default());
}

/// A press drawn for something else than what the review shows now sends
/// nothing, and the gate never hears of it.
#[test]
fn a_press_drawn_for_an_earlier_review_sends_nothing() {
    let mut rt = reviewed(By::Pointer);
    let kept = super::super::super::stdio::saving::as_drawn(&rt.state, crate::state::FIRST)
        .expect("Save program can be pressed");
    // The settings are read again, at another generation.
    rt.update(|s, _| {
        super::super::super::opened_mut(s, crate::state::FIRST)
            .unwrap()
            .stdio
            .settings_due_for_test();
        s.wake_for_poll();
    });
    settle(&mut rt);
    let mut show = show_of(&["other"]);
    show.base_generation += 1;
    answer_settings(&mut rt, Some(show));
    assert!(enabled(&rt, keys::SAVE_PROGRAM));
    passed();
    rt.update(|s, tx| kept(s, tx));
    settle(&mut rt);
    assert_eq!(sent_so_far(&rt), Sent::default());
    assert!(passed().is_empty());
}

#[test]
fn a_window_a_script_drives_saves_nothing() {
    let mut rt = reviewed(By::Pointer);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, keys::SAVE_PROGRAM);
    settle(&mut rt);
    assert_eq!(sent_so_far(&rt), Sent::default());
}

/// Save program and the Safety level page never change settings at the same
/// time: while one does, the other waits and says why.
#[test]
fn save_program_and_the_safety_level_wait_for_each_other() {
    let mut rt = reviewed(By::Pointer);
    rt.update(|s, _| start_a_level_change(s));
    settle(&mut rt);
    assert!(shows(&rt, save::LEVEL_CHANGING));
    assert!(!enabled(&rt, keys::SAVE_PROGRAM));
    press(&mut rt, keys::SAVE_PROGRAM);
    assert_eq!(sent_so_far(&rt), Sent::default());

    let mut rt = reviewed(By::Pointer);
    assert!(!rt.state.data.settings_safety.program_saving());
    press(&mut rt, keys::SAVE_PROGRAM);
    assert!(rt.state.data.settings_safety.program_saving());
    let plan = exact_plan(&rt);
    answer_plan(&mut rt, plan);
    assert!(rt.state.data.settings_safety.program_saving());
    answer_apply(&mut rt, Answer::Applied(8));
    assert!(!rt.state.data.settings_safety.program_saving());
}

/// Apply on the Safety level page went through the gate and is out.
pub(super) fn start_a_level_change(s: &mut App) {
    let levels = alfonso_core::wire::settings::safety::decode_levels(include_bytes!(
        "../../../../../fixtures/config-settings-v1/safety-levels-directions.reply.json"
    ))
    .unwrap();
    let page = &mut s.data.settings_safety.page;
    let Some(Settings::Read { serial }) = page.begin_read() else {
        panic!("the first read is due");
    };
    page.read_answered(serial, safety::Read::Levels(Box::new(levels)), None);
    let operation = alfonso_core::wire::settings::safety::SafetyLevel::ALL
        .into_iter()
        .find_map(|level| {
            page.pick(level);
            page.operation()
        })
        .expect("some level changes settings here");
    page.send_apply(&operation).expect("the level's plan");
}
