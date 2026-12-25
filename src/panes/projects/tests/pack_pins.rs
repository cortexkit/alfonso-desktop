//! The memory pack picker offers only the fleet's selected pins whose
//! verified manifest qualifies them for the project's kind, and a press
//! drawn for a pick that has since changed or gone, held across a frame or
//! made in another window, sends nothing.

use super::{pack::*, *};

/// The Projects pane's number in the window `rt` drives.
fn projects_pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .shown_panes(None::<&str>)
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Projects)
        .expect("the Projects pane")
        .0
}

fn pack(name: &str, version: &str) -> Pack {
    Pack {
        name: name.into(),
        version: version.into(),
    }
}

/// Entorhinal for pj-atlas answering every change as made.
fn accepting() -> impl FnMut(Op, Value) -> Option<Result<Vec<u8>, CallError>> + Send + 'static {
    entorhinal(|op, params| {
        Ok(match op {
            Op::ProjectClearPack => answer(CLEARED, params),
            _ => answer(SET, params),
        })
    })
}

/// Replaces the fleet's record of what is installed with `rows`.
fn reinstall(rt: &mut Runtime<App>, rows: Vec<Value>) {
    rt.update(move |s, _| s.data.cloud_catalog.installed = Some(record(&rows)));
    settle(rt, 2);
}

/// The open question's number, as its change is drawn for it.
fn question_number(rt: &Runtime<App>) -> u64 {
    rt.state
        .panes
        .projects
        .pack_question
        .as_ref()
        .expect("the question is open")
        .number
}

#[test]
fn the_pin_inventory_stays_wanted_until_the_question_is_closed() {
    let calls = Calls::default();
    let mut rt = pack_window(&calls, accepting());
    open_atlas(&mut rt);
    pick(&mut rt, DEFAULT_CHOICE);
    until(&mut rt, |rt| top_of(rt, QUESTION).is_some());
    let which = rt.state.windows.first_id();
    assert!(
        pack_picker_open(&rt.state, which),
        "the review lost its source of pin changes"
    );
    key(&mut rt, Key::Escape);
    until(&mut rt, |rt| {
        rt.state.panes.projects.pack_question.is_none()
    });
    assert!(!pack_picker_open(&rt.state, which));
    assert!(pack_writes(&calls).is_empty());
}

#[test]
fn a_press_on_version_one_cannot_select_version_two_when_the_row_updates() {
    let calls = Calls::default();
    let mut rt = pack_window(&calls, accepting());
    open_atlas(&mut rt);
    press(&mut rt, PACK_BUTTON);
    until(&mut rt, |rt| rect_of(rt, DEFAULT_CHOICE).is_some());
    let [x, y, w, h] = rect_of(&rt, DEFAULT_CHOICE).unwrap();
    rt.pointer_down(x + w * 0.5, y + h * 0.5);
    reinstall(
        &mut rt,
        vec![
            selected("@example/atlas-memory", "1.0.0"),
            selected("@example/memory-clear", "2.0.0"),
        ],
    );
    rt.pointer_up(x + w * 0.5, y + h * 0.5);
    settle(&mut rt, 3);
    assert!(
        rt.state
            .panes
            .projects
            .pack_picker
            .as_ref()
            .unwrap()
            .picked
            .is_none(),
        "a release on the replacement selected it"
    );
    press(&mut rt, DEFAULT_CHOICE);
    until(&mut rt, |rt| rect_of(rt, &use_key()).is_some());
    assert_eq!(
        rt.state.panes.projects.pack_picker.as_ref().unwrap().picked,
        Some(pack("@example/memory-clear", "2.0.0"))
    );
    assert!(pack_writes(&calls).is_empty());
}

/// The middle of the control keyed `key`, where a pointer presses it.
fn middle(rt: &Runtime<App>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("no control {key}"));
    (x + w * 0.5, y + h * 0.5)
}

/// The pins of pj-atlas's pack and of the kind's default at `version`.
fn pins_with_default_at(version: &str) -> Vec<Value> {
    vec![
        selected("@example/atlas-memory", "1.0.0"),
        selected("@example/memory-clear", version),
    ]
}

/// A pointer held on "Use ‹pack›…" while the fleet moves the pack to
/// another version opens no question when it is released, and reads and
/// sends nothing; a fresh pick of the new version and a fresh press do.
#[test]
fn a_held_use_press_across_a_new_version_asks_nothing() {
    let calls = Calls::default();
    let mut rt = pack_window(&calls, accepting());
    open_atlas(&mut rt);
    press(&mut rt, PACK_BUTTON);
    until(&mut rt, |rt| rect_of(rt, DEFAULT_CHOICE).is_some());
    press(&mut rt, DEFAULT_CHOICE);
    until(&mut rt, |rt| rect_of(rt, &use_key()).is_some());
    crate::gate::take_authorized();
    let (x, y) = middle(&rt, &use_key());
    rt.pointer_down(x, y);
    reinstall(&mut rt, pins_with_default_at("2.0.0"));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(rt.state.panes.projects.pack_question.is_none());
    assert!(sent(&calls, Op::ProjectPackChangePreview).is_empty());
    rt.frame(1.);
    press(&mut rt, DEFAULT_CHOICE);
    until(&mut rt, |rt| rect_of(rt, &use_key()).is_some());
    press(&mut rt, &use_key());
    until(&mut rt, |rt| {
        top_of(rt, "Use @example/memory-clear 2.0.0?").is_some()
    });
    assert_eq!(sent(&calls, Op::ProjectPackChangePreview).len(), 1);
    assert!(pack_writes(&calls).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

/// A pointer held on the question's change while its pick moves to
/// another version, or while another question takes its place, sends
/// nothing and passes nothing through the input gate when released; a
/// fresh press on the question as it stands then sends exactly one change.
#[test]
fn a_held_confirm_press_across_a_change_or_a_new_question_sends_nothing() {
    let calls = Calls::default();
    let mut rt = pack_window(&calls, accepting());
    open_atlas(&mut rt);
    pick(&mut rt, DEFAULT_CHOICE);
    until(&mut rt, |rt| top_of(rt, QUESTION).is_some());
    crate::gate::take_authorized();

    // The pick moves to another version while the pointer is down.
    let (x, y) = middle(&rt, &confirm_key());
    rt.pointer_down(x, y);
    reinstall(&mut rt, pins_with_default_at("2.0.0"));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(pack_writes(&calls).is_empty(), "a press on a changed pick");
    reinstall(&mut rt, pins_with_default_at("1.0.0"));
    rt.frame(1.);
    until(&mut rt, |rt| rect_of(rt, &confirm_key()).is_some());

    // Another question for the same change takes the first one's place
    // while the pointer is down.
    let first = question_number(&rt);
    let (x, y) = middle(&rt, &confirm_key());
    rt.pointer_down(x, y);
    let pane = projects_pane(&rt);
    let clear = pack("@example/memory-clear", "1.0.0");
    rt.update(move |s, tx| {
        for action in [
            Action::PackCancel,
            Action::PackPicker {
                project: "pj-atlas".into(),
                domain: "@example/atlas-domain".into(),
            },
            Action::PackChoose(clear.clone()),
            Action::PackUse(clear.clone()),
        ] {
            actions::activate(s, action, pane, tx);
        }
    });
    until(&mut rt, |rt| {
        question_number(rt) != first && rect_of(rt, &confirm_key()).is_some()
    });
    assert_eq!(
        middle(&rt, &confirm_key()),
        (x, y),
        "the change is where it was"
    );
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(
        pack_writes(&calls).is_empty(),
        "a press on the first question"
    );
    assert!(crate::gate::take_authorized().is_empty());

    rt.frame(1.);
    press(&mut rt, &confirm_key());
    until(&mut rt, |_| !pack_writes(&calls).is_empty());
    assert_eq!(sent(&calls, Op::ProjectSetPack).len(), 1);
    assert_eq!(pack_writes(&calls).len(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// The picker lists the pack in use and the fleet's pins with a verified
/// project manifest for the kind; a pack only the catalog's online list
/// has, and a pinned pack whose manifest isn't held, are not offered.
#[test]
fn projects_pack_picker_offers_only_the_fleets_verified_pins() {
    let calls = Calls::default();
    let mut rt = pack_window(&calls, accepting());
    open_atlas(&mut rt);
    press(&mut rt, PACK_BUTTON);
    until(&mut rt, |rt| rect_of(rt, DEFAULT_CHOICE).is_some());
    assert!(rect_of(&rt, "projects-pack-choice:@example/atlas-memory").is_some());
    for absent in ["@example/online-only", "@example/unverified"] {
        assert!(
            rect_of(&rt, &format!("projects-pack-choice:{absent}")).is_none(),
            "{absent} is offered"
        );
    }
    assert!(top_of(&rt, "From the catalog").is_none());
    assert!(pack_writes(&calls).is_empty());
}

/// Whichever order the record lists an update's two versions in, the
/// picker offers the version the fleet selected, the question previews that
/// version, and the change names it.
#[test]
fn projects_pack_pick_follows_the_selected_version_in_either_row_order() {
    for reversed in [false, true] {
        let calls = Calls::default();
        let mut rt = pack_window(&calls, accepting());
        let mut previous = selected("@example/updated", "1.0.0");
        previous["pinned"] = json!(false);
        let mut rows = vec![previous, selected("@example/updated", "2.0.0")];
        if reversed {
            rows.reverse();
        }
        rows.push(selected("@example/atlas-memory", "1.0.0"));
        reinstall(&mut rt, rows);
        open_atlas(&mut rt);
        crate::gate::take_authorized();
        pick(&mut rt, "projects-pack-choice:@example/updated");
        until(&mut rt, |rt| {
            top_of(rt, "Use @example/updated 2.0.0?").is_some()
        });
        assert_eq!(
            sent(&calls, Op::ProjectPackChangePreview).last(),
            Some(&json!({"project_id":"pj-atlas","name":"@example/updated","version":"2.0.0"})),
            "reversed: {reversed}"
        );
        // The count shown is the one the preview of that version gave.
        assert!(top_of(&rt, COUNTED).is_some());
        assert!(pack_writes(&calls).is_empty());
        press(&mut rt, &confirm_key());
        until(&mut rt, |_| !sent(&calls, Op::ProjectSetPack).is_empty());
        let sets = sent(&calls, Op::ProjectSetPack);
        assert_eq!(sets.len(), 1);
        assert_eq!(
            (&sets[0]["name"], &sets[0]["version"]),
            (&json!("@example/updated"), &json!("2.0.0")),
            "reversed: {reversed}"
        );
        assert_eq!(crate::gate::take_authorized().len(), 1);
    }
}

/// "Use ‹pack›…" drawn for a version the fleet has since replaced opens no
/// question and reads nothing; the picker no longer offers the change.
#[test]
fn projects_pack_use_held_across_a_new_selection_does_nothing() {
    let calls = Calls::default();
    let mut rt = pack_window(&calls, accepting());
    open_atlas(&mut rt);
    press(&mut rt, PACK_BUTTON);
    until(&mut rt, |rt| rect_of(rt, DEFAULT_CHOICE).is_some());
    press(&mut rt, DEFAULT_CHOICE);
    until(&mut rt, |rt| rect_of(rt, &use_key()).is_some());
    let mut previous = selected("@example/memory-clear", "1.0.0");
    previous["pinned"] = json!(false);
    reinstall(
        &mut rt,
        vec![
            selected("@example/atlas-memory", "1.0.0"),
            previous,
            selected("@example/memory-clear", "2.0.0"),
        ],
    );
    let pane = projects_pane(&rt);
    rt.update(move |s, tx| {
        actions::activate(
            s,
            Action::PackUse(pack("@example/memory-clear", "1.0.0")),
            pane,
            tx,
        );
    });
    settle(&mut rt, 3);
    assert!(rt.state.panes.projects.pack_question.is_none());
    assert!(sent(&calls, Op::ProjectPackChangePreview).is_empty());
    assert!(
        rect_of(&rt, &use_key()).is_none(),
        "the pick was of a version no longer selected"
    );
    assert!(pack_writes(&calls).is_empty());
}

/// The question's change, pressed as drawn for another question, or after
/// the pick lost its verified manifest, sends nothing and passes nothing
/// through the input gate; once the pin stands again, the same press sends
/// exactly one change.
#[test]
fn projects_pack_confirm_rechecks_the_pick_before_sending() {
    let calls = Calls::default();
    let mut rt = pack_window(&calls, accepting());
    open_atlas(&mut rt);
    pick(&mut rt, DEFAULT_CHOICE);
    until(&mut rt, |rt| top_of(rt, QUESTION).is_some());
    crate::gate::take_authorized();
    let number = question_number(&rt);
    let pane = projects_pane(&rt);
    let confirm = move |rt: &mut Runtime<App>, number: u64| {
        rt.update(move |s, tx| actions::activate(s, Action::PackConfirm(number), pane, tx));
        settle(rt, 3);
    };
    confirm(&mut rt, number + 1);
    assert!(
        pack_writes(&calls).is_empty(),
        "a press for another question"
    );

    let mut unverified = selected("@example/memory-clear", "1.0.0");
    unverified.as_object_mut().unwrap().remove("memory_profile");
    reinstall(
        &mut rt,
        vec![selected("@example/atlas-memory", "1.0.0"), unverified],
    );
    assert!(
        top_of(&rt, "What this change would do can’t be read right now.").is_some(),
        "the question no longer offers the change"
    );
    assert!(rect_of(&rt, &confirm_key()).is_none());
    confirm(&mut rt, number);
    assert!(pack_writes(&calls).is_empty(), "the pick lost its manifest");
    assert!(crate::gate::take_authorized().is_empty());

    reinstall(
        &mut rt,
        vec![
            selected("@example/atlas-memory", "1.0.0"),
            selected("@example/memory-clear", "1.0.0"),
        ],
    );
    assert!(top_of(&rt, QUESTION).is_some());
    confirm(&mut rt, number);
    until(&mut rt, |_| !pack_writes(&calls).is_empty());
    assert_eq!(sent(&calls, Op::ProjectSetPack).len(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert_eq!(pack_writes(&calls).len(), 1);
}

/// A pick, "Use ‹pack›…" and the question's change each act only in the
/// window they were opened in: the same presses from a second window on
/// the same project send nothing.
#[test]
fn projects_pack_presses_from_another_window_send_nothing() {
    let calls = Calls::default();
    let mut rt = pack_window(&calls, accepting());
    crate::windows::let_tests_open_windows();
    rt.key(KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut rt, 2);
    let b = rt.shared_window_keys()[0].to_owned();
    open_atlas(&mut rt);
    press(&mut rt, PACK_BUTTON);
    until(&mut rt, |rt| rect_of(rt, DEFAULT_CHOICE).is_some());
    press(&mut rt, DEFAULT_CHOICE);
    until(&mut rt, |rt| rect_of(rt, &use_key()).is_some());
    let pane = projects_pane(&rt);
    let clear = pack("@example/memory-clear", "1.0.0");
    let from_b = |rt: &mut Runtime<App>, action: Action| {
        rt.with_window(&b, |window| {
            window.update(move |s, tx| actions::activate(s, action, pane, tx));
            settle(window, 2);
        })
        .expect("the second window is open");
    };
    from_b(&mut rt, Action::PackUse(clear.clone()));
    assert!(rt.state.panes.projects.pack_question.is_none());
    press(&mut rt, &use_key());
    until(&mut rt, |rt| top_of(rt, QUESTION).is_some());
    crate::gate::take_authorized();
    let number = question_number(&rt);
    from_b(&mut rt, Action::PackConfirm(number));
    settle(&mut rt, 2);
    assert!(pack_writes(&calls).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    press(&mut rt, &confirm_key());
    until(&mut rt, |_| !pack_writes(&calls).is_empty());
    assert_eq!(pack_writes(&calls).len(), 1);
}
