//! Pinning the kind's default pack by its name and following the kind's
//! default are two separate choices in the picker: the first pins the
//! installed version of that pack, the second stops pinning and shows the
//! pack and version the preview of the change resolves before anything is
//! sent, or changes nothing when the preview can't name one.

use super::{pack::*, *};

/// Entorhinal for pj-atlas answering every change as made, whose preview
/// of following the default resolves to `default` (left out when none).
fn resolving(
    default: Option<Value>,
) -> impl FnMut(Op, Value) -> Option<Result<Vec<u8>, CallError>> + Send + 'static {
    let mut inner = entorhinal(|op, params| {
        Ok(match op {
            Op::ProjectClearPack => answer(CLEARED, params),
            _ => answer(SET, params),
        })
    });
    move |op, params| {
        if op == Op::ProjectPackChangePreview && params.get("name").is_none() {
            let mut reply = answer(CLEAR_PREVIEW, &params);
            let result = reply["result"].as_object_mut().unwrap();
            match &default {
                Some(default) => {
                    result.insert("default".into(), default.clone());
                }
                None => {
                    result.remove("default");
                }
            }
            return Some(bytes(&reply));
        }
        inner(op, params)
    }
}

/// The kind's default pack, picked by its name, is pinned at its installed
/// version like any other pack: the question previews that pack, and the
/// change sets it, never a clear.
#[test]
fn projects_pack_the_defaults_pack_by_name_is_pinned_not_followed() {
    let calls = Calls::default();
    let mut rt = pack_window(&calls, resolving(None));
    open_atlas(&mut rt);
    press(&mut rt, PACK_BUTTON);
    until(&mut rt, |rt| rect_of(rt, DEFAULT_ROW).is_some());
    assert!(rect_of(&rt, DEFAULT_CHOICE).is_some(), "both choices stand");
    press(&mut rt, &Action::PackPickerCancel.id());
    crate::gate::take_authorized();
    pick(&mut rt, DEFAULT_CHOICE);
    until(&mut rt, |rt| {
        rt.state
            .panes
            .projects
            .pack_question
            .as_ref()
            .is_some_and(|question| question.answer.is_some())
    });
    settle(&mut rt, 2);
    assert!(
        top_of(&rt, QUESTION).is_some(),
        "picking the default's pack by name asked about following the default"
    );
    assert_eq!(
        sent(&calls, Op::ProjectPackChangePreview).last(),
        Some(&json!({"project_id":"pj-atlas","name":"@example/memory-clear","version":"1.0.0"}))
    );
    press(&mut rt, &confirm_key());
    until(&mut rt, |_| !pack_writes(&calls).is_empty());
    let sets = sent(&calls, Op::ProjectSetPack);
    assert_eq!(sets.len(), 1);
    assert_eq!(
        (&sets[0]["name"], &sets[0]["version"]),
        (&json!("@example/memory-clear"), &json!("1.0.0"))
    );
    assert!(sent(&calls, Op::ProjectClearPack).is_empty());
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// "Use the default" previews the change with the project alone, and the
/// question names the pack and the exact version that resolves to, here
/// the pinned pack's own name at a version other than the one installed;
/// its change is a clear that names no pack.
#[test]
fn projects_pack_following_the_default_names_the_resolved_pack_and_version() {
    let calls = Calls::default();
    let mut rt = pack_window(
        &calls,
        resolving(Some(
            json!({"state":"chosen","name":"@example/atlas-memory",
            "version":"2.0.0","selected_by":"domain_default"}),
        )),
    );
    open_atlas(&mut rt);
    crate::gate::take_authorized();
    pick_default(&mut rt);
    let question = "Use @example/atlas-memory 2.0.0, the default for @example/atlas-domain?";
    until(&mut rt, |rt| top_of(rt, question).is_some());
    assert_eq!(
        sent(&calls, Op::ProjectPackChangePreview).last(),
        Some(&json!({"project_id":"pj-atlas"}))
    );
    assert!(pack_writes(&calls).is_empty());
    press(&mut rt, &confirm_key());
    until(&mut rt, |_| !pack_writes(&calls).is_empty());
    let clears = sent(&calls, Op::ProjectClearPack);
    assert_eq!(clears.len(), 1);
    assert_eq!(clears[0]["project_id"], "pj-atlas");
    assert!(clears[0].get("name").is_none() && clears[0].get("version").is_none());
    assert!(sent(&calls, Op::ProjectSetPack).is_empty());
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// When the preview can't name the default, the question offers no change,
/// and a press of its change, as drawn for it, sends nothing: the project
/// keeps its pack.
#[test]
fn projects_pack_an_unknown_default_changes_nothing() {
    let calls = Calls::default();
    let mut rt = pack_window(&calls, resolving(None));
    open_atlas(&mut rt);
    crate::gate::take_authorized();
    pick_default(&mut rt);
    until(&mut rt, |rt| {
        top_of(
            rt,
            "The pack this project would use can’t be read right now.",
        )
        .is_some()
    });
    assert!(rect_of(&rt, &confirm_key()).is_none());
    let number = rt
        .state
        .panes
        .projects
        .pack_question
        .as_ref()
        .expect("the question is open")
        .number;
    let pane = rt
        .state
        .shown_panes(None::<&str>)
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Projects)
        .expect("the Projects pane")
        .0;
    rt.update(move |s, tx| actions::activate(s, Action::PackConfirm(number), pane, tx));
    settle(&mut rt, 3);
    assert!(pack_writes(&calls).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert!(
        top_of(&rt, "@example/atlas-memory").is_some(),
        "the pack stays"
    );
}
