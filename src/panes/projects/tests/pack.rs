//! A project's memory pack: the question before a change, the gated write,
//! and the way back, against Entorhinal's recorded replies.

use super::*;
use crate::screen_tests::labelled;
use alfonso_core::wire::projects::kinds::{Answer, Installed, installed_reply};

pub(super) const CLEAR_PREVIEW: &str =
    include_str!("../../../../fixtures/memory-pack-v1/pack-change-preview-clear.json");
const COUNT_PREVIEW: &str =
    include_str!("../../../../fixtures/memory-pack-v1/pack-change-preview-count.json");
pub(super) const CLEARED: &str =
    include_str!("../../../../fixtures/memory-pack-v1/clear-pack-reply.json");
pub(super) const SET: &str =
    include_str!("../../../../fixtures/memory-pack-v1/set-pack-reply.json");

/// The question about pinning the kind's default pack by its name.
pub(super) const QUESTION: &str = "Use @example/memory-clear 1.0.0?";
/// The question about following the kind's default, as the preview of the
/// change resolves it.
pub(super) const DEFAULT_QUESTION: &str =
    "Use @example/memory-clear 1.0.0, the default for @example/atlas-domain?";
pub(super) const COUNTED: &str = "3 of this project’s memories are in categories that pack doesn’t have. They are kept and Fonsos still see them. The nightly upkeep stops maintaining them.";
/// The pack row once pj-atlas follows its kind's default again.
pub(super) const ON_DEFAULT: &str = "Version 1.0.0 · the default for @example/atlas-domain";
/// The picker's choice of the kind's default pack by its name.
pub(super) const DEFAULT_CHOICE: &str = "projects-pack-choice:@example/memory-clear";
/// The picker's choice of following the kind's default, apart from any
/// pack by name.
pub(super) const DEFAULT_ROW: &str = "projects-pack-choice-default";

/// A served memory-pack sample's reply, moved to the project, and the pack,
/// that the request names. The samples were served for another project.
pub(super) fn answer(text: &str, params: &Value) -> Value {
    let rows: Vec<Value> = serde_json::from_str(text).unwrap();
    let mut reply = rows[0]["reply"].clone();
    if let Some(result) = reply.get_mut("result") {
        result["project_id"] = params["project_id"].clone();
        for member in ["target_pack", "pack"] {
            if result[member].is_object() {
                result[member]["name"] = params["name"].clone();
                result[member]["version"] = params["version"].clone();
            }
        }
    }
    reply
}

/// Entorhinal for pj-atlas: its pack read follows the changes it accepts,
/// and `write` answers each change.
pub(super) fn entorhinal(
    mut write: impl FnMut(Op, &Value) -> Result<Value, CallError> + Send + 'static,
) -> impl FnMut(Op, Value) -> Option<Result<Vec<u8>, CallError>> + Send + 'static {
    let mut held = pin(SAMPLE, "memory-pack");
    move |op, params| match op {
        Op::ProjectGetPack => Some(bytes(&held)),
        Op::ProjectPackChangePreview if params.get("name").is_some() => {
            Some(bytes(&answer(COUNT_PREVIEW, &params)))
        }
        Op::ProjectPackChangePreview => Some(bytes(&answer(CLEAR_PREVIEW, &params))),
        // Entorhinal here doesn't offer the kinds of project, so the signed
        // catalog defaults it holds name pj-atlas's kind's default pack.
        Op::ProjectCatalogDefaults => Some(bytes(&json!({"result":{"defaults":[
            {"domain":"@example/atlas-domain","pack":"@example/memory-clear"}
        ]}}))),
        Op::ProjectClearPack | Op::ProjectSetPack => Some(write(op, &params).map(|reply| {
            if op == Op::ProjectClearPack {
                held = json!({"result":{"project_id":"pj-atlas","state":"unset"}});
            } else {
                held["result"]["state"] = json!("set");
                held["result"]["pack"] = reply["result"]["pack"].clone();
            }
            serde_json::to_vec(&reply).unwrap()
        })),
        _ => None,
    }
}

pub(super) fn pack_window(
    calls: &Calls,
    reply: impl FnMut(Op, Value) -> Option<Result<Vec<u8>, CallError>> + Send + 'static,
) -> Runtime<App> {
    let mut rt = window((1400., 1000.), calls, |_, _| None);
    rt.update(|s, _| {
        calls.install_answers(s, reply);
        installed_packs(s);
    });
    rt
}

/// A memory pack's row in the fleet's record of what is installed, as the
/// selected version, with the verified manifest of a project pack that
/// serves pj-atlas's kind.
pub(super) fn selected(name: &str, version: &str) -> Value {
    json!({"kind":"memory-profile","name":name,"version":version,
        "publisher":{"scope":"@example"},"used_by":{"agents":[],"projects":[],"computer":[]},
        "pinned":true,"here":"active","memory_profile":{"role":"project",
        "serves":["@example/atlas-domain"],"default_for":[],"summary":"A pack."}})
}

/// The record of what is installed made of `rows`, read by its own decoder.
pub(super) fn record(rows: &[Value]) -> Answer<Vec<Installed>> {
    let reply = json!({"result": {"packages": rows}});
    Answer::Read(installed_reply(&serde_json::to_vec(&reply).unwrap()).unwrap())
}

/// What pj-atlas's picker can offer: the fleet's pins of the kind's default
/// and of the pack pj-atlas pins, each with its verified manifest. The
/// catalog's online list also has a pack for the kind that nothing
/// installed, and the record a pinned pack whose manifest isn't held: the
/// picker offers neither.
fn installed_packs(s: &mut App) {
    let mut unverified = selected("@example/unverified", "1.0.0");
    unverified.as_object_mut().unwrap().remove("memory_profile");
    s.data.cloud_catalog.installed = Some(record(&[
        selected("@example/atlas-memory", "1.0.0"),
        selected("@example/memory-clear", "1.0.0"),
        unverified,
    ]));
    let page = json!({"schema":"ck-catalog-browse/v1","packages":[
        {"name":"@example/online-only","kind":"memory-profile","latest_version":"1.0.0",
        "summary":"A pack.","first_party":true,"published_at":"2026-10-01T09:00:00Z",
        "memory":{"role":"project","serves":["@example/atlas-domain"],
        "default_for":["@example/atlas-domain"]}}
    ]});
    let page =
        alfonso_core::wire::cloud_catalog::browse::decode(&serde_json::to_vec(&page).unwrap())
            .unwrap();
    s.data.cloud_catalog.packages = Some(page.packages);
}

fn refusal(record: Value) -> CallError {
    CallError::Module(serde_json::from_value(record).unwrap())
}

/// A route that closed before Entorhinal's reply came back: the change may
/// or may not have been made.
fn lost() -> CallError {
    CallError::RouteDead(Box::new(subc_protocol::ErrorBody::new(
        "unknown_channel",
        "the route is no longer open",
    )))
}

pub(super) fn sent(calls: &Calls, op: Op) -> Vec<Value> {
    calls
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|(sent, _)| *sent == op)
        .map(|(_, bytes)| serde_json::from_slice::<Value>(bytes).unwrap()["params"].clone())
        .collect()
}

pub(super) fn pack_writes(calls: &Calls) -> Vec<Vec<u8>> {
    calls
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|(op, _)| matches!(op, Op::ProjectClearPack | Op::ProjectSetPack))
        .map(|(_, bytes)| bytes.clone())
        .collect()
}

pub(super) fn open_atlas(rt: &mut Runtime<App>) {
    press(rt, "projects-project:pj-atlas");
    until(rt, |rt| rect_of(rt, PACK_BUTTON).is_some());
    assert!(top_of(rt, "@example/atlas-memory").is_some());
    assert!(top_of(rt, "Version 1.0.0").is_some());
    assert!(labelled(rt, "Change Memory pack").is_some());
}

/// The key of "Use ‹pack›…", whichever pack it is drawn for.
pub(super) fn use_key() -> String {
    Action::PackUse(Pack {
        name: String::new(),
        version: String::new(),
    })
    .id()
}

/// The key of the question's change, whichever question it is drawn for.
pub(super) fn confirm_key() -> String {
    Action::PackConfirm(0).id()
}

/// The key of "Use the default…" under the picker.
pub(super) fn use_default_key() -> String {
    Action::PackUseDefault.id()
}

/// Opens the pack picker, picks "Use the default" in it and presses its
/// "Use the default…".
pub(super) fn pick_default(rt: &mut Runtime<App>) {
    press(rt, PACK_BUTTON);
    until(rt, |rt| rect_of(rt, DEFAULT_ROW).is_some());
    press(rt, DEFAULT_ROW);
    until(rt, |rt| rect_of(rt, &use_default_key()).is_some());
    press(rt, &use_default_key());
}

/// Opens the pack picker and picks `choice` in it, then presses its
/// "Use ‹pack›…".
pub(super) fn pick(rt: &mut Runtime<App>, choice: &str) {
    press(rt, PACK_BUTTON);
    until(rt, |rt| rect_of(rt, choice).is_some());
    press(rt, choice);
    until(rt, |rt| rect_of(rt, &use_key()).is_some());
    press(rt, &use_key());
}

/// Picking "Use the default" while pj-atlas pins its own pack asks the
/// question about following the default again, sends one gated clear, and
/// the picker then takes the project back to the pack it had.
#[test]
fn projects_pack_clear_asks_first_then_sends_one_gated_clear_and_offers_the_way_back() {
    let calls = Calls::default();
    let mut rt = pack_window(
        &calls,
        entorhinal(|op, params| {
            Ok(match op {
                Op::ProjectClearPack => answer(CLEARED, params),
                _ => answer(SET, params),
            })
        }),
    );
    open_atlas(&mut rt);
    crate::gate::take_authorized();
    pick_default(&mut rt);
    until(&mut rt, |rt| top_of(rt, DEFAULT_QUESTION).is_some());
    assert!(top_of(&rt, COUNTED).is_some());
    assert_eq!(
        sent(&calls, Op::ProjectPackChangePreview).last(),
        Some(&json!({"project_id":"pj-atlas"})),
        "the question previews a clear"
    );
    assert!(
        pack_writes(&calls).is_empty(),
        "the picker and the question change nothing"
    );
    assert!(crate::gate::take_authorized().is_empty());
    assert!(
        rect_of(&rt, PACK_BUTTON).is_none(),
        "the question's buttons stand in for the row's"
    );

    press(&mut rt, &confirm_key());
    until(&mut rt, |rt| top_of(rt, ON_DEFAULT).is_some());
    let clears = sent(&calls, Op::ProjectClearPack);
    assert_eq!(clears.len(), 1);
    assert_eq!(clears[0]["project_id"], "pj-atlas");
    assert!(
        clears[0]["request_key"]
            .as_str()
            .is_some_and(|key| !key.is_empty())
    );
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1, "one press authorises one change");
    assert_eq!(passed[0].kind, "project.clear_pack");
    assert_eq!(passed[0].target, "pj-atlas");
    assert_eq!(passed[0].choice.as_bytes(), pack_writes(&calls)[0]);
    // The row now shows the default it falls back to, read for the row.
    assert!(top_of(&rt, "@example/memory-clear").is_some());
    assert!(top_of(&rt, DEFAULT_QUESTION).is_none());

    // The way back is the pack it had, picked in the picker.
    pick(&mut rt, "projects-pack-choice:@example/atlas-memory");
    until(&mut rt, |rt| {
        top_of(rt, "Use @example/atlas-memory 1.0.0?").is_some()
    });
    assert_eq!(
        sent(&calls, Op::ProjectPackChangePreview).last(),
        Some(&json!({"project_id":"pj-atlas","name":"@example/atlas-memory","version":"1.0.0"}))
    );
    assert!(top_of(&rt, COUNTED).is_some());
    press(&mut rt, &confirm_key());
    until(&mut rt, |rt| top_of(rt, ON_DEFAULT).is_none());
    let sets = sent(&calls, Op::ProjectSetPack);
    assert_eq!(sets.len(), 1);
    assert_eq!(
        (&sets[0]["name"], &sets[0]["version"]),
        (&json!("@example/atlas-memory"), &json!("1.0.0"))
    );
    assert_ne!(
        sets[0]["request_key"], clears[0]["request_key"],
        "each press is its own change"
    );
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert_eq!(pack_writes(&calls).len(), 2, "nothing was sent again");
}

#[test]
fn projects_pack_question_closes_on_escape_and_cancel_without_a_write() {
    let calls = Calls::default();
    let mut rt = pack_window(&calls, entorhinal(|_, params| Ok(answer(CLEARED, params))));
    open_atlas(&mut rt);
    crate::gate::take_authorized();
    pick_default(&mut rt);
    until(&mut rt, |rt| top_of(rt, DEFAULT_QUESTION).is_some());
    key(&mut rt, Key::Escape);
    until(&mut rt, |rt| top_of(rt, DEFAULT_QUESTION).is_none());
    assert!(
        rect_of(&rt, DETAIL).is_some(),
        "Esc closed only the question"
    );
    pick_default(&mut rt);
    until(&mut rt, |rt| top_of(rt, DEFAULT_QUESTION).is_some());
    press(&mut rt, &Action::PackCancel.id());
    until(&mut rt, |rt| top_of(rt, DEFAULT_QUESTION).is_none());
    assert!(labelled(&rt, "Change Memory pack").is_some());
    // The picker itself closes without a write too.
    press(&mut rt, PACK_BUTTON);
    until(&mut rt, |rt| rect_of(rt, DEFAULT_CHOICE).is_some());
    press(&mut rt, &Action::PackPickerCancel.id());
    until(&mut rt, |rt| rect_of(rt, DEFAULT_CHOICE).is_none());
    assert!(pack_writes(&calls).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn projects_pack_declined_prompt_says_so_under_the_row_and_offers_no_retry() {
    let calls = Calls::default();
    let mut rt = pack_window(
        &calls,
        entorhinal(|_, _| Err(refusal(pin(WRITES, "register-cancel")))),
    );
    open_atlas(&mut rt);
    pick_default(&mut rt);
    until(&mut rt, |rt| top_of(rt, DEFAULT_QUESTION).is_some());
    press(&mut rt, &confirm_key());
    let words = Failure::Refusal("operator_declined".into()).words();
    until(&mut rt, |rt| top_of(rt, words).is_some());
    assert!(top_of(&rt, DEFAULT_QUESTION).is_none());
    assert!(rect_of(&rt, &Action::Retry(Target::Pack("pj-atlas".into())).id()).is_none());
    assert!(
        labelled(&rt, "Change Memory pack").is_some(),
        "nothing changed"
    );
    assert!(top_of(&rt, ON_DEFAULT).is_none(), "nothing changed");
    assert_eq!(pack_writes(&calls).len(), 1);
}

#[test]
fn projects_pack_lost_reply_retries_only_on_a_press_with_the_same_key() {
    let calls = Calls::default();
    let mut tries = 0;
    let mut rt = pack_window(
        &calls,
        entorhinal(move |_, params| {
            tries += 1;
            if tries == 1 {
                Err(lost())
            } else {
                Ok(answer(CLEARED, params))
            }
        }),
    );
    open_atlas(&mut rt);
    pick_default(&mut rt);
    until(&mut rt, |rt| top_of(rt, DEFAULT_QUESTION).is_some());
    press(&mut rt, &confirm_key());
    until(&mut rt, |rt| {
        top_of(rt, Failure::Unanswered.words()).is_some()
    });
    settle(&mut rt, 10);
    assert_eq!(
        pack_writes(&calls).len(),
        1,
        "a lost reply is never resent on its own"
    );
    let retry = Action::Retry(Target::Pack("pj-atlas".into())).id();
    press(&mut rt, &retry);
    until(&mut rt, |rt| top_of(rt, ON_DEFAULT).is_some());
    let writes = pack_writes(&calls);
    assert_eq!(writes.len(), 2);
    assert_eq!(
        writes[0], writes[1],
        "Try again sends the same change with the same key"
    );
}
