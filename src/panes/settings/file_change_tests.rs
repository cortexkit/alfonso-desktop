//! The review of a change made in a settings file outside the app, pressed
//! as a person presses it: Approve and Undo the changes each pass the input
//! gate, once, for exactly the plan shown; the watch reads the change when a
//! module's row names one; and Return on the title bar's Approvals row opens
//! Settings on the review.

use alfonso_core::gate::Gate;
use alfonso_core::model::AskKind;
use alfonso_core::panes::settings::file_change::{self as rules, Act, Answer, Origin, Read};
use alfonso_core::wire::settings::file_change::RefusedFile;
use alfonso_core::wire::settings::{decode_plan, decode_watch};

use super::edits::{enter, wait_for};
use super::*;
use crate::dialog::Dialog;
use crate::source::settings_waiting::{
    Request as Call, take_answer, take_capture, take_read, take_watch,
};

/// A linked window with no other approval waiting, the change read, and a
/// stand-in for the connection that records what would be sent.
fn waiting_window() -> Runtime<App> {
    waiting_in(window())
}

fn waiting_in(mut rt: Runtime<App>) -> Runtime<App> {
    rt.update(|s, _| {
        s.settings_waiting.calls = Some(Vec::new());
        linked(s);
        s.model
            .asks
            .retain(|ask| ask.kind == AskKind::Ask && ask.hire.is_none());
        s.data
            .device_approvals
            .landed(Ok((Vec::new().into(), Vec::new())));
        crate::panes::settings::waiting_change_scene(s, false);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    rt
}

fn writes(rt: &Runtime<App>) -> Vec<rules::Request> {
    rt.state
        .settings_waiting
        .calls
        .as_deref()
        .unwrap()
        .iter()
        .filter_map(|call| match call {
            Call::Write(request) | Call::ProgramWrite(request) => Some(request.clone()),
            _ => None,
        })
        .collect()
}

fn review(rt: &mut Runtime<App>) {
    rt.update(file_change::open);
    wait_for(rt, |rt| rect_of(rt, file_change::APPROVE).is_some());
    let serial = opening_read(rt);
    rt.update(|s, _| {
        let change = s.data.settings_waiting.waiting.change().unwrap().clone();
        crate::shown::Shown::apply(&mut s.data.settings_waiting, |inbox| {
            inbox
                .waiting
                .read_told(serial, Read::Plan(Box::new(change.plan)), change.origin)
        });
    });
    settle(rt, 2);
}

fn opening_read(rt: &Runtime<App>) -> u64 {
    let reads: Vec<_> = rt
        .state
        .settings_waiting
        .calls
        .as_ref()
        .unwrap()
        .iter()
        .filter_map(|call| match call {
            Call::Status { serial, .. } => Some(*serial),
            _ => None,
        })
        .collect();
    let [one] = reads.as_slice() else {
        panic!("expected one refresh on open: {reads:?}")
    };
    *one
}

fn operation(rt: &Runtime<App>, act: Act) -> alfonso_core::gate::Operation {
    rt.state
        .data
        .settings_waiting
        .waiting
        .operation(act)
        .expect("the review offers it")
}

fn raised_under_a_press(rt: &mut Runtime<App>) {
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
}

fn settled(rt: &mut Runtime<App>) {
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    let _ = crate::gate::take_authorized();
}

fn shows(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn waiting_programs(rt: &mut Runtime<App>, reply: &serde_json::Value) {
    let plan = decode_plan(reply.to_string().as_bytes()).unwrap();
    rt.update(|s, _| {
        crate::shown::Shown::apply(&mut s.data.settings_waiting, |inbox| {
            inbox.waiting.recheck();
            let serial = inbox.waiting.begin_read().unwrap();
            inbox
                .waiting
                .read_answered(serial, Read::Plan(Box::new(plan)))
        });
        s.settings_waiting.calls.as_mut().unwrap().clear();
    });
}

fn program_review(rt: &mut Runtime<App>, reply: &serde_json::Value) {
    waiting_programs(rt, reply);
    rt.update(file_change::open);
    wait_for(rt, |rt| shows(rt, "settings-change-body"));
    let serial = opening_read(rt);
    let plan = decode_plan(reply.to_string().as_bytes()).unwrap();
    rt.update(|s, _| take_read(&mut s.data, serial, Read::Plan(Box::new(plan))));
}

#[track_caller]
fn wait_for_program_frame(rt: &mut Runtime<App>, ready: impl Fn(&Runtime<App>) -> bool) {
    wait_for(rt, |rt| {
        // Headless Rune lays the window out but doesn't run its native
        // frame-drawn hook. Pass along the geometry the frame just drew.
        crate::windows::frame_drawn(rt);
        ready(rt)
    });
}

#[test]
fn settings_file_change_draws_each_program_recording() {
    for (name, title, words, approve) in [
        (
            "added",
            "A program was added outside Alfonso",
            "/home/me/tools/weather",
            true,
        ),
        (
            "path-changed",
            "A program was changed outside Alfonso",
            "/home/me/tools/weather-new",
            true,
        ),
        (
            "file-changed",
            "A program’s file was replaced outside Alfonso",
            "The same path, another file",
            true,
        ),
        (
            "options-changed",
            "A program was changed outside Alfonso",
            "Variables",
            true,
        ),
        (
            "removed",
            "A program was removed outside Alfonso",
            "Stops as soon as you approve",
            true,
        ),
        (
            "switched-off",
            "A program was changed outside Alfonso",
            "Switched off",
            true,
        ),
        (
            "release-replaced-by-hand",
            "A program’s file was replaced outside Alfonso",
            "/home/me/bin/ck-basal",
            true,
        ),
        (
            "reserved-capabilities-changed",
            "CortexKit’s own settings were changed outside Alfonso",
            "Other settings of CortexKit",
            true,
        ),
        (
            "two-at-once",
            "2 programs were changed outside Alfonso",
            "/home/me/bin/ck-basal",
            true,
        ),
        (
            "incomplete",
            "Settings were changed outside Alfonso",
            "Alfonso can’t show all of this change",
            false,
        ),
    ] {
        let mut rt = waiting_window();
        let reply = super::super::scenes::program_recording(name);
        program_review(&mut rt, &reply);
        wait_for(&mut rt, |rt| {
            rt.accessibility_json().to_string().contains(words)
        });
        let spoken = rt.accessibility_json().to_string();
        assert!(spoken.contains(title), "{name}: {spoken}");
        assert_eq!(shows(&rt, file_change::APPROVE), approve, "{name}");
        assert!(!shows(&rt, file_change::UNDO), "{name}");
        assert!(shows(&rt, "settings-program-close"), "{name}");
        if matches!(name, "removed" | "switched-off") {
            assert!(!spoken.contains("with your rights"));
        }
    }
}

#[test]
fn settings_file_change_hidden_values_have_individual_spoken_show_buttons() {
    use serde_json::json;
    let mut rt = waiting_window();
    let mut reply = super::super::scenes::program_recording("options-changed");
    let changes = &mut reply["view"]["plan"]["changeset"];
    const KEY: &str = "example_key_ed3a1cbe10d2a35a48900d44e213";
    const PLAIN: &str = "lemon curd";
    const ARG: &str = "concealed-argument";
    let entry = &mut changes["launch_manifests"]["my-weather"]["entry"]["new"]["value"];
    entry["args"] = json!(["--forecast", format!("--token={ARG}")]);
    entry["env"] = json!({"API_KEY":KEY,"UNITS":PLAIN});
    let entry = entry.clone();
    changes["policy_changes"][0]["new"]["value"]["modules"]["my-weather"] = entry;
    program_review(&mut rt, &reply);
    wait_for(&mut rt, |rt| {
        rt.accessibility_json()
            .to_string()
            .contains("Show Option 2, after")
    });
    let spoken = rt.accessibility_json().to_string();
    for hidden in [KEY, PLAIN, ARG] {
        assert!(!spoken.contains(hidden));
        assert!(
            !rt.selected_text()
                .as_deref()
                .is_some_and(|text| text.contains(hidden))
        );
    }
    assert!(spoken.contains("Show API_KEY, after"));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let path = rt
        .elements()
        .into_iter()
        .find(|element| {
            element.text.as_deref() == Some("/home/me/tools/weather") && !element.exiting
        })
        .unwrap()
        .rect;
    let [x, y, w, h] = path;
    rt.pointer_move(x + 1., y + h / 2.);
    rt.pointer_down(x + 1., y + h / 2.);
    rt.frame(0.);
    rt.pointer_move(x + w - 1., y + h / 2.);
    rt.frame(0.);
    rt.pointer_up(x + w - 1., y + h / 2.);
    rt.frame(0.);
    press(
        &mut rt,
        Key::Command('c'),
        Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..Mods::default()
        },
    );
    let copied = clipboard
        .content()
        .expect("the readable program path can be copied");
    assert!(copied.text().contains("tools/weather"));
    for hidden in [KEY, PLAIN, ARG] {
        assert!(!copied.text().contains(hidden));
    }
    let list = rt
        .state
        .data
        .settings_waiting
        .waiting
        .review(&Default::default(), &Default::default(), &|_| None)
        .unwrap()
        .list;
    enter(&mut rt, &format!("program-value-{list}-0-2-1-true"));
    wait_for(&mut rt, |rt| {
        rt.accessibility_json().to_string().contains(PLAIN)
    });
    let spoken = rt.accessibility_json().to_string();
    assert!(!spoken.contains(KEY));
    assert!(!spoken.contains(ARG));
    assert!(spoken.contains("Hide UNITS, after"));
}

#[test]
fn settings_file_change_keyboard_reads_a_long_program_review_before_approval() {
    use serde_json::{Map, Value, json};
    let mut rt = waiting_window();
    let mut reply = super::super::scenes::program_recording("added");
    let changes = &mut reply["view"]["plan"]["changeset"];
    let template = changes["launch_manifests"]["my-weather"].clone();
    let mut modules = Map::new();
    let mut manifest = Map::new();
    let long = "forecast ".repeat(444) + "once";
    assert_eq!(long.len(), 4000);
    for at in 0..40 {
        let name = format!("weather-{at:02}");
        let mut item = template.clone();
        if at == 0 {
            item["entry"]["new"]["value"]["args"] = json!([long]);
        }
        modules.insert(name.clone(), item["entry"]["new"]["value"].clone());
        manifest.insert(name, item);
    }
    changes["launch_manifests"] = Value::Object(manifest);
    changes["policy_changes"][0]["new"]["value"]["modules"] = Value::Object(modules);
    program_review(&mut rt, &reply);
    wait_for_program_frame(&mut rt, |rt| {
        rt.accessibility_json()
            .to_string()
            .contains("Scroll to the end to approve")
    });
    let last_program = |rt: &Runtime<App>| top_of(rt, "weather-39").is_some();
    assert!(!last_program(&rt));
    settled(&mut rt);
    let cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    press(&mut rt, Key::Enter, cmd);
    assert!(writes(&rt).is_empty());
    push(&mut rt, Key::End);
    wait_for_program_frame(&mut rt, |rt| {
        rt.state
            .data
            .settings_waiting
            .waiting
            .operation(Act::Approve)
            .is_some()
    });
    assert!(last_program(&rt));
    press(&mut rt, Key::Enter, cmd);
    assert_eq!(writes(&rt).len(), 1);
}

#[test]
fn settings_file_change_withdraws_program_approval_on_a_replacement_or_late_refusal() {
    use serde_json::json;
    let initial = super::super::scenes::program_recording("added");
    let replacement = super::super::scenes::program_recording("path-changed");
    for refused in [
        None,
        Some("config_changed_since_review"),
        Some("plan_stale"),
    ] {
        let mut rt = waiting_window();
        program_review(&mut rt, &initial);
        wait_for_program_frame(&mut rt, |rt| {
            rt.state
                .data
                .settings_waiting
                .waiting
                .operation(Act::Approve)
                .is_some()
        });
        settled(&mut rt);
        if let Some(code) = refused {
            enter(&mut rt, file_change::APPROVE);
            let [sent] = writes(&rt).try_into().ok().unwrap();
            let mut reply = super::super::scenes::program_recording("apply-after-file-changed");
            reply["code"] = json!(code);
            let error = subc_client_rs::CallError::Module(serde_json::from_value(reply).unwrap());
            let answer = rules::program_apply_answer(Err(&error));
            rt.update(|s, _| take_answer(&mut s.data, &sent, answer));
        }
        // The fixture uses the same fixed digest for both plans; different
        // executable evidence cannot count as the same review.
        let plan = decode_plan(replacement.to_string().as_bytes()).unwrap();
        rt.update(|s, _| {
            crate::shown::Shown::apply(&mut s.data.settings_waiting, |inbox| {
                inbox.waiting.recheck();
                let serial = inbox.waiting.begin_read().unwrap();
                inbox
                    .waiting
                    .read_answered(serial, Read::Plan(Box::new(plan)))
            });
        });
        wait_for(&mut rt, |rt| {
            rt.accessibility_json()
                .to_string()
                .contains("This change has changed. Read it again.")
        });
        assert!(!shows(&rt, file_change::APPROVE));
        assert_eq!(writes(&rt).len(), usize::from(refused.is_some()));
    }
}

#[test]
fn settings_file_change_program_card_and_settings_open_one_program_review() {
    use serde_json::json;
    let mut rt = waiting_window();
    let mut card = waiting_card(&rt);
    let reply = super::super::scenes::program_recording("added");
    waiting_programs(&mut rt, &reply);
    card["configPlan"]["plan_digest"] = reply["view"]["digest"].clone();
    card["configPlan"]["base_revision"] = json!("1");
    // The card itself can't approve this plan; it is still the one entry
    // that links to the full file review.
    card["configPlan"]["program_change"] = json!(true);
    file_card(&mut rt, Some(&card));
    assert_eq!(crate::approvals_panel::ordered(&rt.state).len(), 1);
    assert!(matches!(
        crate::source::settings_waiting::decision(&rt.state),
        Some(rules::Decision::Card(_))
    ));
    rt.update(|s, tx| crate::approvals_panel::toggle(s, true, tx));
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| {
        matches!(
            &*rt.state.windows.first().dialog,
            Some(Dialog::SettingsChange)
        )
    });
    assert!(
        rt.state
            .view_of(rt.window_key())
            .root
            .panes()
            .iter()
            .any(|(_, component)| *component == Component::Settings)
    );
    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    rt.update(file_change::open);
    wait_for(&mut rt, |rt| {
        matches!(
            &*rt.state.windows.first().dialog,
            Some(Dialog::SettingsChange)
        )
    });
    assert!(writes(&rt).is_empty());
}

#[test]
fn settings_file_change_keeps_the_command_quote_on_its_own_file() {
    let mut rt = waiting_window();
    rt.update(|s, _| {
        // Use the ordinary local review, not the scene's pre-filled author.
        // The last field moves to the top because it loosens a protection.
        let mut plan = crate::panes::settings::fonsos_change_plan(false);
        let author = s.model.agents.first_mut().unwrap();
        author.name = "Cedar".into();
        plan.raw["authors"] = serde_json::json!([{
            "by": "command", "agent_id": author.id, "description": "Check the project boundary"
        }]);
        plan.raw["field_authors"] = serde_json::json!([{}, {}, {"authors":[0]}]);
        let mut read = None;
        crate::shown::Shown::apply(&mut s.data.settings_waiting, |inbox| {
            inbox.waiting.recheck();
            read = inbox.waiting.begin_read();
            true
        });
        take_read(&mut s.data, read.unwrap(), Read::Plan(Box::new(plan)));
    });
    review(&mut rt);
    let shown = rt.elements();
    let quote = shown
        .iter()
        .find(|e| {
            !e.exiting
                && e.text
                    .as_deref()
                    .is_some_and(|s| s.contains("Check the project boundary"))
        })
        .expect("the review lost the command description");
    assert!(
        quote.path.contains("settings-change-module-aft"),
        "{}",
        quote.path
    );
    assert_eq!(
        quote.text.as_deref(),
        Some("Cedar wrote: “Check the project boundary”")
    );
    assert!(shown.iter().any(|e| !e.exiting
        && e.path.contains("settings-change-module-aft")
        && e.text.as_deref() == Some("Changed while a command of Cedar ran.")));
    assert!(writes(&rt).is_empty());
}

#[test]
fn settings_file_change_late_author_updates_the_open_review_without_reusing_a_press() {
    for (act, key) in [
        (Act::Approve, file_change::APPROVE),
        (Act::Undo, file_change::UNDO),
    ] {
        let mut rt = waiting_in(window_of((1200., 560.)));
        rt.update(|s, _| crate::panes::settings::fonsos_change_scene(s));
        rt.update(file_change::open);
        wait_for(&mut rt, |rt| rect_of(rt, key).is_some());
        let serial = opening_read(&rt);
        settled(&mut rt);
        let before = operation(&rt, act);
        let [x, y, w, h] = rect_of(&rt, key).unwrap();
        let (x, y) = (x + w / 2., y + h / 2.);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.);
        rt.update(|s, _| {
            let mut plan = s
                .data
                .settings_waiting
                .waiting
                .change()
                .unwrap()
                .plan
                .clone();
            plan.raw["authors"] =
                serde_json::json!([{"by":"tool", "agent_id": s.model.agents[0].id}]);
            let mut authors = vec![serde_json::json!({}); plan.fields.len()];
            authors[0] = serde_json::json!({"authors":[0]});
            plan.raw["field_authors"] = serde_json::json!(authors);
            take_read(&mut s.data, serial, Read::Plan(Box::new(plan)));
        });
        wait_for(&mut rt, |rt| {
            rt.elements().iter().any(|e| {
                !e.exiting
                    && e.text
                        .as_deref()
                        .is_some_and(|t| t.starts_with("Changed by "))
            })
        });
        assert_eq!(operation(&rt, act), before);
        // The button went down when the row grew taller, and the pointer goes
        // with it. So the new review alone invalidates the press, not a miss.
        let [bx, by, bw, bh] = rect_of(&rt, key).unwrap();
        let (x, y) = (bx + bw / 2., by + bh / 2.);
        rt.pointer_move(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt, 3);
        assert!(writes(&rt).is_empty());
        assert!(crate::gate::take_authorized().is_empty());
        assert_eq!(opening_read(&rt), serial);
        settled(&mut rt);
        enter(&mut rt, key);
        assert_eq!(writes(&rt).len(), 1);
        assert_eq!(crate::gate::take_authorized(), [before]);
    }
}

#[test]
fn settings_file_change_approve_passes_the_gate_once_for_the_plan_shown() {
    let mut rt = waiting_window();
    review(&mut rt);
    let approve = operation(&rt, Act::Approve);
    raised_under_a_press(&mut rt);
    enter(&mut rt, file_change::APPROVE);
    assert!(
        writes(&rt).is_empty(),
        "a press the gate refuses sends nothing"
    );
    settled(&mut rt);
    enter(&mut rt, file_change::APPROVE);
    let sent = rules::Request {
        act: Act::Approve,
        digest: approve.target.clone(),
    };
    assert_eq!(writes(&rt), std::slice::from_ref(&sent));
    assert_eq!(crate::gate::take_authorized(), [approve]);
    wait_for(&mut rt, |rt| shows(rt, file_change::WAITING));
    // While the computer's check waits, Command-Return sends nothing more.
    press(
        &mut rt,
        Key::Enter,
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    assert_eq!(writes(&rt).len(), 1);
    rt.update(|s, _| take_answer(&mut s.data, &sent, Answer::Done));
    wait_for(&mut rt, |rt| rt.state.windows.first().dialog.is_none());
    assert!(
        rt.state.data.settings_waiting.waiting.approval().is_none(),
        "an approved change leaves the Approvals list"
    );
}

#[test]
fn settings_file_change_withdrawn_while_open_cannot_be_approved_by_shortcut() {
    let mut rt = waiting_window();
    review(&mut rt);
    assert!(shows(&rt, file_change::APPROVE) && shows(&rt, file_change::UNDO));
    let opening = opening_read(&rt);
    rt.update(|s, _| crate::source::settings_waiting::recheck(s));
    let serial = |rt: &Runtime<App>| {
        rt.state
            .settings_waiting
            .calls
            .as_ref()
            .unwrap()
            .iter()
            .rev()
            .find_map(|call| match call {
                Call::Status { serial, .. } => Some(*serial),
                _ => None,
            })
    };
    // The opening read already finished. Only the next one can withdraw it.
    wait_for(&mut rt, |rt| serial(rt).is_some_and(|id| id > opening));
    let read = serial(&rt).unwrap();
    rt.update(|s, _| take_read(&mut s.data, read, Read::Nothing));
    settled(&mut rt);
    press(
        &mut rt,
        Key::Enter,
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    assert!(writes(&rt).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    wait_for(&mut rt, |rt| has(rt, rules::gone_words()));
    assert!(!shows(&rt, file_change::APPROVE) && !shows(&rt, file_change::UNDO));
}

/// The list grows while a press is under way. The press began on a button of
/// the list the person saw, so letting go sends nothing, neither for that
/// list nor for the new one. The next press is for the new list.
#[test]
fn settings_file_change_that_grew_under_a_press_needs_a_press_of_its_own() {
    for (act, control) in [
        (Act::Approve, file_change::APPROVE),
        (Act::Undo, file_change::UNDO),
    ] {
        // So low that the review fills it, and its buttons stay where they
        // are when the list grows.
        let mut rt = waiting_in(window_of((1200., 560.)));
        rt.update(|s, _| crate::panes::settings::fonsos_change_scene(s));
        review(&mut rt);
        settled(&mut rt);
        let old = operation(&rt, act);
        let [x, y, w, h] = rect_of(&rt, control).unwrap();
        let (x, y) = (x + w / 2., y + h / 2.);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.);
        rt.update(|s, _| {
            crate::shown::Shown::apply(&mut s.data.settings_waiting, |inbox| {
                inbox.waiting.recheck();
                let serial = inbox.waiting.begin_read().expect("no read is under way");
                let plan = crate::panes::settings::fonsos_change_plan(true);
                let change = inbox.waiting.change().expect("a change waits");
                let origin = Origin {
                    came_in: Some(1),
                    ..change.origin.clone()
                };
                inbox
                    .waiting
                    .read_told(serial, Read::Plan(Box::new(plan)), origin)
            });
        });
        wait_for(&mut rt, |rt| shows(rt, file_change::CAME_IN));
        assert!(has(&rt, "1 more change came in. Please look again."));
        let new = operation(&rt, act);
        assert_ne!(old.target, new.target);
        // The button stands where it stood: only the list changed.
        let [bx, by, bw, bh] = rect_of(&rt, control).unwrap();
        assert!((bx..bx + bw).contains(&x) && (by..by + bh).contains(&y));
        rt.pointer_up(x, y);
        settle(&mut rt, 3);
        assert!(writes(&rt).is_empty(), "{act:?} began on the old list");
        assert!(crate::gate::take_authorized().is_empty());

        settled(&mut rt);
        enter(&mut rt, control);
        assert_eq!(
            writes(&rt),
            [rules::Request {
                act,
                digest: new.target.clone()
            }]
        );
        assert_eq!(crate::gate::take_authorized(), [new]);
    }
}

#[test]
fn settings_file_change_undo_passes_the_gate_and_says_why_a_file_was_left() {
    let mut rt = waiting_window();
    review(&mut rt);
    let undo = operation(&rt, Act::Undo);
    assert_eq!(undo.kind, "config.revert");
    raised_under_a_press(&mut rt);
    enter(&mut rt, file_change::UNDO);
    assert!(
        writes(&rt).is_empty(),
        "a press the gate refuses sends nothing"
    );
    settled(&mut rt);
    enter(&mut rt, file_change::UNDO);
    let sent = rules::Request {
        act: Act::Undo,
        digest: undo.target.clone(),
    };
    assert_eq!(writes(&rt), std::slice::from_ref(&sent));
    assert_eq!(crate::gate::take_authorized(), [undo]);
    rt.update(|s, _| {
        take_answer(
            &mut s.data,
            &sent,
            Answer::Files(vec![RefusedFile {
                path: "/Users/example/.config/cortexkit/magic-context.jsonc".into(),
                code: Some("config_changed_since_review".into()),
                message: "the user file changed since planning".into(),
            }]),
        )
    });
    wait_for(&mut rt, |rt| {
        has(
            rt,
            "magic-context.jsonc: the user file changed since planning",
        ) && shows(rt, file_change::REVIEW_AGAIN)
    });
    assert!(!shows(&rt, file_change::UNDO) && !shows(&rt, file_change::APPROVE));
    // The refusal read the change again; Return, wherever the keyboard is,
    // shows what that read finds, here the same change to try again.
    let serial = rt
        .state
        .settings_waiting
        .calls
        .as_deref()
        .unwrap()
        .iter()
        .rev()
        .find_map(|call| match call {
            Call::Status { serial, .. } => Some(*serial),
            _ => None,
        })
        .expect("the refusal reads the change again");
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| has(rt, rules::READING));
    rt.update(|s, _| {
        take_read(
            &mut s.data,
            serial,
            Read::Plan(Box::new(crate::panes::settings::waiting_change_plan(false))),
        )
    });
    wait_for(&mut rt, |rt| shows(rt, file_change::UNDO));
    assert_eq!(operation(&rt, Act::Undo).target, sent.digest);
}

/// A delivery for the waiting file, made from the same fields as the file
/// review. The captured approval sample has a different project and clock.
fn waiting_card(rt: &Runtime<App>) -> serde_json::Value {
    let plan = &rt
        .state
        .data
        .settings_waiting
        .waiting
        .change()
        .unwrap()
        .plan;
    let source: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-plan-local-v1.1/dedup-key.json"
    ))
    .unwrap();
    let mut record = source["operator_reads"][0]["reply"]["result"]["records"][0].clone();
    record.as_object_mut().unwrap().remove("expiresAtMs");
    record.as_object_mut().unwrap().remove("expiresInMs");
    record["configPlan"]["plan_digest"] = json!(plan.digest);
    record["configPlan"]["base_revision"] = json!(plan.base_revision.to_string());
    let changes = plan.raw["plan"]["changeset"]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| {
            json!({
                "module_id":field["module_id"], "path":field["path"],
                "new":field["new"]["value"], "old":field["old"]["value"],
                "old_source":"user", "new_source":"user", "apply":field["apply"]
            })
        })
        .collect::<Vec<_>>();
    record["configPlan"]["changes"] = json!(changes);
    // The Settings scene changes two modules, one of which needs a restart.
    // An empty transition list would claim every change takes effect live.
    let delivery: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-plan-filed-v1/own-file.json"
    ))
    .unwrap();
    let mut transition = delivery["operator_reads"][0]["reply"]["result"]["records"][0]
        ["configPlan"]["apply"]["modules"][0].clone();
    let modules = [("magic-context", "live"), ("fusiform", "module_restart")].map(|(id, when)| {
        transition["module_id"] = json!(id);
        transition["transition"] = json!(when);
        transition.clone()
    });
    record["configPlan"]["apply"]["modules"] = json!(modules);
    let card = alfonso_core::wire::consent::card(&record).unwrap();
    card.plan
        .as_ref()
        .unwrap()
        .shown_in_full(&|_| None, &|_| None)
        .expect("the test card must disclose every change");
    record
}

#[test]
fn one_pending_file_has_one_decision_even_when_a_card_arrives_later() {
    use alfonso_core::wire::consent::{self, Update};
    let mut rt = waiting_window();
    let mut record = waiting_card(&rt);
    let count = |rt: &Runtime<App>| crate::approvals_panel::ordered(&rt.state).len();
    assert_eq!(
        count(&rt),
        1,
        "a file still needs a decision without a card"
    );
    let card = consent::card(&record).unwrap();
    rt.update(|s, _| {
        s.data.approvals.apply(Update::All(vec![card]));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    assert_eq!(rt.state.data.approvals.cards.len(), 1);
    assert_eq!(count(&rt), 1, "the card is how to answer that same change");
    let opens_card = |rt: &Runtime<App>| matches!(rt.state.windows.first().dialog.as_ref(), Some(Dialog::Ask(opened)) if opened.id == "el_1");
    rt.update(file_change::open);
    wait_for(&mut rt, opens_card);
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| rt.state.windows.first().dialog.is_none());
    rt.update(|s, tx| crate::approvals_panel::toggle(s, true, tx));
    settle(&mut rt, 3);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, opens_card);
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| rt.state.windows.first().dialog.is_none());
    record["elicitationId"] = json!("other-computer");
    let remote = consent::card(&record).unwrap();
    rt.update(|s, _| {
        s.data
            .approvals
            .apply_there("studio", Update::All(vec![remote]));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    assert_eq!(count(&rt), 2, "another computer is an independent decision");
    rt.update(|s, _| {
        s.data.approvals.apply(Update::All(vec![]));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    assert_eq!(
        count(&rt),
        2,
        "withdrawal does not mean the file was applied"
    );
    assert!(matches!(
        crate::source::settings_waiting::decision(&rt.state),
        Some(rules::Decision::File(_))
    ));
    assert!(writes(&rt).is_empty());
}

#[test]
fn tagged_filed_card_and_file_review_are_one_decision() {
    use alfonso_core::wire::consent::{self, Update};
    let mut rt = waiting_window();
    let sample: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-plan-filed-v1.1/own-file-with-decline-does.json"
    ))
    .unwrap();
    let mut record = sample["operator_reads"][6]["reply"]["result"]["records"][0].clone();
    let plan = &rt
        .state
        .data
        .settings_waiting
        .waiting
        .change()
        .unwrap()
        .plan;
    record["configPlan"]["plan_digest"] = json!(plan.digest);
    record["configPlan"]["base_revision"] = json!(plan.base_revision.to_string());
    let card = consent::card(&record).unwrap();
    rt.update(|s, _| {
        s.data.approvals.apply(Update::All(vec![card]));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    assert_eq!(rt.state.data.approvals.cards.len(), 1);
    assert_eq!(crate::approvals_panel::ordered(&rt.state).len(), 1);
    assert!(writes(&rt).is_empty());
}

fn file_card(rt: &mut Runtime<App>, record: Option<&serde_json::Value>) {
    use alfonso_core::wire::consent::{self, Update};
    let cards = record
        .map(|r| consent::card(r).unwrap())
        .into_iter()
        .collect();
    rt.update(|s, _| {
        s.data.apply_approval(Update::All(cards));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(rt, 3);
}

#[test]
fn a_late_card_does_not_open_a_second_review_over_the_same_file() {
    let mut rt = waiting_window();
    let record = waiting_card(&rt);
    review(&mut rt);
    file_card(&mut rt, Some(&record));
    let open_card = |s: &mut App, tx: &mut rune::Tx| {
        assert!(crate::panes::ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Press(tx),
            "el_1"
        ));
    };
    rt.update(open_card);
    settle(&mut rt, 3);
    assert!(
        matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(Dialog::SettingsChange)
        ),
        "keep the review the person is reading"
    );
    assert!(shows(&rt, file_change::APPROVE));
    assert_eq!(crate::approvals_panel::ordered(&rt.state).len(), 1);
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| rt.state.windows.first().dialog.is_none());
    rt.update(open_card);
    wait_for(
        &mut rt,
        |rt| matches!(rt.state.windows.first().dialog.as_ref(), Some(Dialog::Ask(opened)) if opened.id == "el_1"),
    );
    assert!(writes(&rt).is_empty());
}

#[test]
fn a_file_cards_departure_checks_the_service_once_before_enabling_another_press() {
    let mut rt = waiting_window();
    let record = waiting_card(&rt);
    file_card(&mut rt, Some(&record));
    let reads = |rt: &Runtime<App>| {
        rt.state
            .settings_waiting
            .calls
            .as_ref()
            .unwrap()
            .iter()
            .filter_map(|call| match call {
                Call::Status { serial, .. } => Some(*serial),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let before = reads(&rt);
    for serial in &before {
        rt.update(|s, _| {
            let plan = s
                .data
                .settings_waiting
                .waiting
                .change()
                .unwrap()
                .plan
                .clone();
            take_read(&mut s.data, *serial, Read::Plan(Box::new(plan)));
        });
    }
    file_card(&mut rt, None);
    let after = reads(&rt);
    assert_eq!(
        after.len(),
        before.len() + 1,
        "withdrawal needs a status read"
    );
    file_card(&mut rt, None);
    assert_eq!(reads(&rt), after);
    rt.update(file_change::open);
    settle(&mut rt, 3);
    assert!(!shows(&rt, file_change::APPROVE));
    assert!(!shows(&rt, file_change::UNDO));
    let serial = *after.last().unwrap();
    rt.update(|s, _| {
        let plan = s
            .data
            .settings_waiting
            .waiting
            .change()
            .unwrap()
            .plan
            .clone();
        take_read(&mut s.data, serial, Read::Plan(Box::new(plan)));
    });
    wait_for(&mut rt, |rt| {
        shows(rt, file_change::APPROVE) && shows(rt, file_change::UNDO)
    });
    assert_eq!(reads(&rt), after);
    assert!(writes(&rt).is_empty());
}

#[test]
fn settings_file_change_lost_confirmation_stays_locked_from_the_card_too() {
    let mut rt = waiting_window();
    let card = waiting_card(&rt);
    review(&mut rt);
    settled(&mut rt);
    enter(&mut rt, file_change::APPROVE);
    let sent = writes(&rt);
    assert_eq!(sent.len(), 1);
    file_card(&mut rt, Some(&card));
    let locked = |rt: &Runtime<App>| {
        let plan = rt.state.data.approvals.cards["el_1"]
            .plan
            .as_deref()
            .unwrap();
        rt.state
            .data
            .settings_waiting
            .waiting
            .awaiting_file_result(plan)
    };
    assert!(locked(&rt));
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| rt.state.windows.first().dialog.is_none());
    rt.update(|s, _| take_answer(&mut s.data, &sent[0], Answer::Lost));
    settle(&mut rt, 3);
    let last_read = |rt: &Runtime<App>| {
        rt.state
            .settings_waiting
            .calls
            .as_ref()
            .unwrap()
            .iter()
            .rev()
            .find_map(|call| match call {
                Call::Status { serial, .. } => Some(*serial),
                _ => None,
            })
            .unwrap()
    };
    let serial = last_read(&rt);
    rt.update(|s, _| take_read(&mut s.data, serial, Read::Failed("No connection".into())));
    assert!(locked(&rt));
    rt.update(file_change::open);
    wait_for(&mut rt, |rt| last_read(rt) > serial);
    let fresh = last_read(&rt);
    rt.update(|s, _| {
        let plan = s
            .data
            .settings_waiting
            .waiting
            .change()
            .unwrap()
            .plan
            .clone();
        take_read(&mut s.data, fresh, Read::Plan(Box::new(plan)));
    });
    assert!(!locked(&rt));
    assert_eq!(writes(&rt), sent);
}

#[test]
fn a_different_settings_revision_or_plan_never_owns_the_file_review() {
    use alfonso_core::wire::consent::{self, Update};
    let mut rt = waiting_window();
    for (name, value) in [
        ("plan_digest", json!(format!("sha256:{}", "bc".repeat(32)))),
        ("base_revision", json!("98")),
    ] {
        let mut row = waiting_card(&rt);
        row["configPlan"][name] = value;
        let other = consent::card(&row).unwrap();
        rt.update(|s, _| {
            s.data.approvals.apply(Update::All(vec![other]));
            s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        });
        assert!(
            matches!(
                crate::source::settings_waiting::decision(&rt.state),
                Some(rules::Decision::File(_))
            ),
            "{name}"
        );
    }
    assert!(writes(&rt).is_empty());
}

#[test]
fn settings_file_change_return_on_its_approvals_row_opens_settings_on_the_review() {
    let mut rt = waiting_window();
    assert_ne!(
        rt.state.view_of(crate::state::FIRST).id,
        crate::views::SETTINGS_PLACE
    );
    rt.update(|s, tx| crate::approvals_panel::toggle(s, true, tx));
    let digest = operation_target(&rt);
    wait_for(&mut rt, |rt| {
        shows(rt, &format!("approval-settings-{digest}"))
    });
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| {
        matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(Dialog::SettingsChange)
        ) && shows(rt, file_change::APPROVE)
    });
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).id,
        crate::views::SETTINGS_PLACE
    );
    assert_eq!(
        rt.state.windows.first().panes.settings.page,
        Page::Module("magic-context".into())
    );
}

fn operation_target(rt: &Runtime<App>) -> String {
    rt.state
        .data
        .settings_waiting
        .waiting
        .approval()
        .expect("a change waits")
        .digest
        .clone()
}

#[test]
fn settings_project_file_review_captures_once_per_press_and_keeps_the_card() {
    let mut rt = waiting_window();
    rt.update(|s, _| {
        crate::panes::settings::scene(s, super::super::Scene::ProjectWaits);
        crate::panes::settings::waiting_change_scene(s, false);
    });
    let card = operation_target(&rt);
    let approval_count = crate::approvals_panel::ordered(&rt.state).len();
    assert!(approval_count > 0);
    let captures = |rt: &Runtime<App>| -> Vec<u64> {
        rt.state
            .settings_waiting
            .calls
            .as_ref()
            .unwrap()
            .iter()
            .filter_map(|call| match call {
                Call::Capture(list) => Some(*list),
                _ => None,
            })
            .collect()
    };
    let status_reads = |rt: &Runtime<App>| {
        rt.state
            .settings_waiting
            .calls
            .as_ref()
            .unwrap()
            .iter()
            .filter(|call| matches!(call, Call::Status { .. }))
            .count()
    };
    wait_for(&mut rt, |rt| shows(rt, file_change::PROJECT_REVIEW));
    assert!(captures(&rt).is_empty());
    tab_to(&mut rt, file_change::PROJECT_REVIEW);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| has(rt, rules::READING));
    let [first] = captures(&rt).try_into().expect("one press captures once");
    let fixture: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-project-files-v1-pretag/pending-proposal.json"
    ))
    .unwrap();
    let plan = decode_plan(fixture["reply"].to_string().as_bytes()).unwrap();
    rt.update(|s, _| take_capture(&mut s.data, first, Read::Plan(Box::new(plan.clone()))));
    wait_for(&mut rt, |rt| shows(rt, file_change::APPROVE));
    assert_eq!(operation_target(&rt), card);
    assert_eq!(
        crate::approvals_panel::ordered(&rt.state).len(),
        approval_count
    );
    settled(&mut rt);
    enter(&mut rt, file_change::APPROVE);
    let sent = rules::Request {
        act: Act::Approve,
        digest: "sha256:2e48cfeb167d8ea2949f70d2e8e57bf43df9fa4d201a0845df4e2560c93d44c9".into(),
    };
    assert_eq!(writes(&rt), std::slice::from_ref(&sent));
    assert_eq!(crate::gate::take_authorized()[0].target, sent.digest);
    let status_before = status_reads(&rt);
    rt.update(|s, _| take_answer(&mut s.data, &sent, Answer::Changed));
    wait_for(&mut rt, |rt| {
        has(rt, rules::CHANGED_AGAIN) && status_reads(rt) > status_before
    });
    assert!(shows(&rt, file_change::REVIEW_AGAIN));
    assert_eq!(
        captures(&rt),
        [first],
        "no capture before Review again is pressed"
    );
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| has(rt, rules::READING));
    let [_, second] = captures(&rt).try_into().expect("Review again asks once");
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| rt.state.windows.first().dialog.is_none());
    rt.update(|s, _| take_capture(&mut s.data, second, Read::Plan(Box::new(plan))));
    tab_to(&mut rt, file_change::PROJECT_REVIEW);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| has(rt, rules::READING));
    assert_ne!(captures(&rt)[2], second);
    assert!(
        !shows(&rt, file_change::APPROVE),
        "the closed review's plan is gone"
    );
    assert_eq!(writes(&rt), [sent]);
    assert_eq!(operation_target(&rt), card);
    assert_eq!(
        crate::approvals_panel::ordered(&rt.state).len(),
        approval_count
    );
}

#[test]
fn settings_file_change_watch_reads_the_status_when_a_row_names_a_change() {
    let mut rt = window();
    rt.update(|s, _| {
        s.settings_waiting.calls = Some(Vec::new());
        linked(s);
    });
    settle(&mut rt, 3);
    let calls = |rt: &Runtime<App>| rt.state.settings_waiting.calls.clone().unwrap();
    assert_eq!(
        calls(&rt),
        [Call::Watch],
        "the watch opens with Settings closed"
    );
    let event = |pending: Option<&str>| {
        let mut row = json!({"module_id": "magic-context", "status": "adopted", "gated": true});
        if let Some(digest) = pending {
            row["pending_plan"] = json!(digest);
            row["status"] = json!("pending_proposal");
        }
        decode_watch(
            json!({"op": "config.watch", "event": "resync", "stamped": true, "modules": [row]})
                .to_string()
                .as_bytes(),
        )
        .unwrap()
        .unwrap()
    };
    rt.update(|s, _| take_watch(&mut s.data, event(Some("sha256:waiting"))));
    settle(&mut rt, 3);
    assert_eq!(
        calls(&rt)[1..],
        [Call::Status {
            serial: 1,
            rows: Some("sha256:waiting".into())
        }]
    );
}
