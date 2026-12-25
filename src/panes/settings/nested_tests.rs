//! A setting inside a map's entries has a page of its own. Its list or its
//! keys are read and changed at the entry's own address, escaped as a JSON
//! pointer: never at the top-level setting that the schema's pointer,
//! relative to the entry, happens to spell, and never as a top-level
//! table. Each page is reached and pressed the way a person does, by
//! keyboard and by pointer, and the draft's whole plan is read.

use std::time::{Duration, Instant};

use alfonso_core::gate::Gate;
use alfonso_core::wire::settings::{DraftKey, Level, Schema, decode_schema};
use serde_json::{Value, json};

use super::edits::{enter, focus, sheet_value, type_over, value, wait_for};
use super::*;
use crate::source::settings_reads::{Driver, take_registry};

pub(super) const MODULE: &str = sample::READER;

/// A routing module's settings as its schema declares them: an account
/// order every provider falls back to, each provider's own order and
/// output limits per model (marked for the same table as the top-level
/// limits), and each model's own consumers. Model names hold `/` and `~`,
/// which a pointer escapes as `~1` and `~0`.
fn schema() -> Schema {
    let order = json!({"type":"array", "title":"Preferred account order", "x-ck-ordered":true,
        "items":{"type":"string", "pattern":"^[a-z-]+$"}});
    let limits = json!({"type":"object", "title":"Output limit", "x-ck-key-kind":"model_ref",
        "x-ck-table":"per_model",
        "patternProperties":{"^.+$":{"type":"integer", "default":4096}}});
    let properties = json!({
        "accounts": {"type":"object", "title":"Accounts", "properties":{"order": order.clone()}},
        "providers": {"type":"object", "title":"Providers",
            "default": {"anthropic": {"limits": {"anthropic/claude~opus-5-5": 4096}}},
            "additionalProperties": {"type":"object", "properties": {
                "accounts": {"type":"object", "title":"Accounts", "properties":{"order": order}},
                "limits": limits.clone()
            }}},
        "models": {"type":"object", "title":"Models", "x-ck-key-kind":"model_ref",
            "additionalProperties": {"type":"object", "properties": {
                "only_for": {"type":"array", "title":"Allowed consumers",
                    "items":{"type":"string"}}
            }}},
        "limits": limits,
        "streaming": {"type":"object", "title":"Streaming", "x-ck-key-kind":"model_ref",
            "x-ck-table":"per_model",
            "patternProperties":{"^.+$":{"type":"boolean", "default":true}}}
    });
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "nested",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

/// The person's own settings: a value in every place the schema allows
/// one, so a read or a change at the wrong place shows.
fn user() -> Value {
    json!({
        "accounts": {"order": ["global-a", "global-b"]},
        "providers": {
            "anthropic": {
                "accounts": {"order": ["work", "personal"]},
                "limits": {
                    "anthropic/claude~opus-5-5": 8192,
                    "openai/gpt-5-5": 2048,
                    "meta/llama~3": 1024
                }
            },
            "openai": {"accounts": {"order": ["team"]}}
        },
        "models": {
            "anthropic/claude~opus-5-5": {"only_for": ["chat", "review", "plan", "code"]},
            "openai/gpt-5-5": {"only_for": ["chat"]}
        },
        "limits": {"openai/gpt-5-5": 4096, "xai/grok~4": 1000},
        "streaming": {"openai/gpt-5-5": false}
    })
}

/// The module's page at Everywhere, read as the daemon answers.
pub(super) fn routing() -> Runtime<App> {
    let mut rt = window();
    let install = |s: &mut App| sample::install(s, sample::with_user(schema(), user()));
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module(MODULE.into()));
        install(s);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    rt.update(|s, _| {
        install(s);
        s.settings_reads.calls.as_mut().unwrap().clear();
    });
    settle(&mut rt, 4);
    rt
}

fn everywhere() -> DraftKey {
    DraftKey::new(MODULE, Level::User)
}

/// Draws frames until `reached`, for at most two seconds, and says whether
/// it was reached, so the test's own assertion says what went wrong.
pub(super) fn eventually(rt: &mut Runtime<App>, reached: impl Fn(&Runtime<App>) -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(2);
    while !reached(rt) {
        if Instant::now() >= until {
            return false;
        }
        rt.frame(0.);
    }
    true
}

fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text)
}

pub(super) fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.label)
}

pub(super) fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

#[track_caller]
pub(super) fn click_on(rt: &mut Runtime<App>, key: &str) {
    wait_for(rt, |rt| rect_of(rt, key).is_some());
    click(rt, rect_of(rt, key).unwrap());
    settle(rt, 3);
}

fn alt(rt: &mut Runtime<App>, key: Key) {
    press(
        rt,
        key,
        Mods {
            alt: true,
            ..Mods::default()
        },
    );
}

pub(super) fn page(rt: &Runtime<App>) -> Page {
    rt.state.windows.first().panes.settings.page.clone()
}

fn open(rt: &mut Runtime<App>, path: &str) {
    let page = Page::Values(MODULE.into(), path.into());
    rt.update(|s, tx| go(s, pane_id(s), page, tx));
    settle(rt, 4);
}

/// Everything the draft at `key` would send for review, as the
/// `config.plan` call writes its edits; None when it would send nothing.
fn plan(rt: &Runtime<App>, key: &DraftKey) -> Option<Value> {
    let (bases, edits) = rt.state.data.settings.draft_plan_inputs(key)?;
    assert_eq!(bases.keys().collect::<Vec<_>>(), [MODULE]);
    Some(serde_json::to_value(edits).unwrap())
}

/// Anthropic's own account order opens from its entry on the Providers
/// page, reads its own accounts, and Add, a move and a bin change only it:
/// the plan holds that one list, and nothing for the top-level order or
/// another provider.
#[test]
fn settings_a_providers_account_order_is_read_and_changed_at_its_entry() {
    let mut rt = routing();
    let pane = pane_id(&rt.state);
    let list = "/providers/anthropic/accounts/order";
    let providers = value(&rt, "/providers");
    click_on(&mut rt, &providers);
    let entry = value(&rt, "/providers/anthropic");
    enter(&mut rt, &entry);
    let opener = value(&rt, list);
    click_on(&mut rt, &opener);
    assert_eq!(page(&rt), Page::Values(MODULE.into(), list.into()));
    let first = value(&rt, &format!("{list}/0"));
    let second = value(&rt, &format!("{list}/1"));
    assert!(
        eventually(&mut rt, |rt| text_of(rt, &first).as_deref() == Some("work")
            && text_of(rt, &second).as_deref() == Some("personal")),
        "the page reads Anthropic's own order"
    );
    assert!(!shows(&rt, "global-a"), "never the top-level order");
    let add = value(&rt, list);
    enter(&mut rt, &add);
    let item = sheet_value(&mut rt, 0);
    type_over(&mut rt, &item, "backup");
    assert_eq!(
        plan(&rt, &everywhere()),
        None,
        "typing on the sheet is no edit"
    );
    push(&mut rt, Key::Enter);
    // The new item's own row has the keyboard once Add stages it.
    let added = value(&rt, &format!("{list}/2"));
    wait_for(&mut rt, |rt| focused(rt, &added));
    alt(&mut rt, Key::Up);
    click_on(&mut rt, &format!("settings-item-remove-{pane}-{list}/0"));
    assert_eq!(
        plan(&rt, &everywhere()),
        Some(json!([
            {"layer":"user", "module_id":MODULE, "path":list, "set":["backup", "personal"]}
        ]))
    );
}

/// Check the request at the source, not just the draft. Moving Personal to
/// the top must not send a second edit for the default account order.
#[test]
fn review_sends_only_the_account_order_for_one_provider() {
    let mut rt = routing();
    let path = "/providers/anthropic/accounts/order";
    open(&mut rt, path);
    let personal = value(&rt, &format!("{path}/1"));
    wait_for(&mut rt, |rt| {
        text_of(rt, &personal).as_deref() == Some("personal")
    });
    focus(&mut rt, &personal);
    alt(&mut rt, Key::Up);
    enter(&mut rt, review::REVIEW);

    let mut requests = Vec::new();
    for call in calls(&rt) {
        match call {
            Request::LevelPlan { id, edits, .. } => {
                assert_eq!(id.key, everywhere());
                requests.push(serde_json::to_value(edits).unwrap());
            }
            Request::LevelApply { .. } => panic!("Review alone must not apply a change"),
            _ => {}
        }
    }
    assert_eq!(
        requests,
        [json!([{"layer":"user", "module_id":MODULE, "path":path, "set":["personal", "work"]}])]
    );
}

/// A model whose name holds `/` and `~` has its own consumers: its row
/// counts them, its page lists them, and changing one and taking one out
/// changes only that model's list, by keyboard alone.
#[test]
fn settings_a_models_consumers_are_its_own_whatever_its_name_holds() {
    let mut rt = routing();
    let pane = pane_id(&rt.state);
    let entry = "/models/anthropic~1claude~0opus-5-5";
    let list = format!("{entry}/only_for");
    let models = value(&rt, "/models");
    enter(&mut rt, &models);
    let toggle = value(&rt, entry);
    enter(&mut rt, &toggle);
    let opener = value(&rt, &list);
    wait_for(&mut rt, |rt| rect_of(rt, &opener).is_some());
    assert!(
        label_of(&rt, &opener).is_some_and(|label| label.ends_with("chat, review, plan, code")),
        "the row counts the model's own consumers: {:?}",
        label_of(&rt, &opener)
    );
    enter(&mut rt, &opener);
    assert_eq!(page(&rt), Page::Values(MODULE.into(), list.clone()));
    let items: Vec<String> = (0..4).map(|i| value(&rt, &format!("{list}/{i}"))).collect();
    let names = ["chat", "review", "plan", "code"];
    assert!(
        eventually(&mut rt, |rt| items
            .iter()
            .zip(names)
            .all(|(item, name)| text_of(rt, item).as_deref() == Some(name))),
        "the page lists the model's own four consumers"
    );
    type_over(&mut rt, &items[1], "audit");
    enter(&mut rt, &format!("settings-item-remove-{pane}-{list}/3"));
    assert_eq!(
        plan(&rt, &everywhere()),
        Some(json!([
            {"layer":"user", "module_id":MODULE, "path":list, "set":["chat", "audit", "plan"]}
        ]))
    );
}

/// The same nested list under a workspace and under a project: the item
/// added is planned at that level alone, for that workspace or project,
/// and Everywhere's draft holds nothing.
#[test]
fn settings_a_nested_list_changed_under_a_workspace_or_project_stays_there() {
    let list = "/providers/openai/accounts/order";
    for level in [Level::Workspace("W".into()), Level::Project("P".into())] {
        let mut rt = routing();
        let at = DraftKey::new(MODULE, level.clone());
        let (layer, through, above, scope) = match &level {
            Level::Workspace(_) => (
                json!({"layer":"workspace", "workspace_id":"W", "document":{}}),
                Some("workspace"),
                "user",
                json!({"layer":"workspace", "workspace_id":"W"}),
            ),
            _ => (
                json!({"layer":"project", "project_id":"P", "document":{}}),
                None,
                "workspace",
                json!({"layer":"project", "project_id":"P"}),
            ),
        };
        rt.update(|s, _| {
            take_registry(
                &mut s.data,
                Some(
                    serde_json::from_value(json!({
                        "workspaces": [{"workspaceId":"W", "name":"Atlas"}],
                        "projects": [{"projectId":"P", "workspaceId":"W", "name":"Reader"}]
                    }))
                    .unwrap(),
                ),
            );
            s.windows.first_mut().panes.settings.level = level.clone();
            let (_, mut shown) = sample::with_user(schema(), user());
            shown.project_id = Some("P".into());
            shown.through = through.map(String::from);
            shown
                .layers
                .push(serde_json::from_value(layer.clone()).unwrap());
            let mut over = shown.clone();
            over.through = Some(above.into());
            Driver::sample_shows(&mut s.data, &at, shown, over);
        });
        settle(&mut rt, 4);
        open(&mut rt, list);
        let first = value(&rt, &format!("{list}/0"));
        assert!(
            eventually(&mut rt, |rt| text_of(rt, &first).as_deref() == Some("team")),
            "the page reads OpenAI's own order at {level:?}"
        );
        let add = value(&rt, list);
        click_on(&mut rt, &add);
        let item = sheet_value(&mut rt, 0);
        type_over(&mut rt, &item, "team-b");
        assert_eq!(plan(&rt, &at), None, "typing on the sheet is no edit");
        click_on(&mut rt, super::edits::SHEET_ADD);
        let added = value(&rt, &format!("{list}/1"));
        wait_for(&mut rt, |rt| focused(rt, &added));
        let mut edit = json!({"module_id":MODULE, "path":list, "set":["team", "team-b"]});
        edit.as_object_mut()
            .unwrap()
            .extend(scope.as_object().unwrap().clone());
        assert_eq!(plan(&rt, &at), Some(json!([edit])), "at {level:?}");
        assert_eq!(plan(&rt, &everywhere()), None, "nothing Everywhere");
    }
}

/// A provider's own limits per model share the top-level limits' table
/// mark but are no table: the page lists the provider's own keys, and its
/// arrow, typing, bin and Add each change one key of the provider's map,
/// each named by its escaped model name.
#[test]
fn settings_a_providers_limits_are_its_own_keys_never_the_top_level_table() {
    let mut rt = routing();
    let pane = pane_id(&rt.state);
    let map = "/providers/anthropic/limits";
    let providers = value(&rt, "/providers");
    enter(&mut rt, &providers);
    let entry = value(&rt, "/providers/anthropic");
    enter(&mut rt, &entry);
    let opener = value(&rt, map);
    enter(&mut rt, &opener);
    assert_eq!(page(&rt), Page::Values(MODULE.into(), map.into()));
    let opus = format!("{map}/anthropic~1claude~0opus-5-5");
    let gpt = format!("{map}/openai~1gpt-5-5");
    let llama = format!("{map}/meta~1llama~03");
    let gpt_box = value(&rt, &gpt);
    assert!(
        eventually(&mut rt, |rt| text_of(rt, &gpt_box).as_deref()
            == Some("2,048")),
        "the page reads Anthropic's own limits"
    );
    assert!(
        rect_of(&rt, &format!("settings-table-rows-{pane}-{map}")).is_none()
            && !shows(&rt, "xai/grok~4"),
        "a provider's limits are never the top-level table"
    );
    enter(&mut rt, &format!("settings-reset-{pane}-{opus}"));
    type_over(&mut rt, &gpt_box, "3000");
    click_on(&mut rt, &format!("settings-remove-{pane}-{llama}"));
    let add = value(&rt, map);
    click_on(&mut rt, &add);
    let input = crate::dialog::model::SEARCH;
    wait_for(&mut rt, |rt| focused(rt, input));
    // Routing lists the model; the pointer picks it, and Return adds it.
    super::edits::answer_routing(&mut rt, &[("google", "gemini~pro")]);
    click_on(
        &mut rt,
        &crate::dialog::model::choice_key("google", "gemini~pro"),
    );
    focus(&mut rt, input);
    push(&mut rt, Key::Enter);
    let gemini = format!("{map}/google~1gemini~0pro");
    assert_eq!(
        plan(&rt, &everywhere()),
        Some(json!([
            {"layer":"user", "module_id":MODULE, "path":opus, "remove":true},
            {"layer":"user", "module_id":MODULE, "path":gpt, "set":3000},
            {"layer":"user", "module_id":MODULE, "path":llama, "remove":true},
            {"layer":"user", "module_id":MODULE, "path":gemini, "set":4096}
        ]))
    );
}

/// An item of a nested list that breaks its rule is fixed on that list's
/// own page: the Fix button at the foot of the settings pane, where
/// changes wait for review, takes the keyboard to the item itself, and the
/// fix changes only that list.
#[test]
fn settings_fix_takes_the_keyboard_to_the_nested_item_it_names() {
    let mut rt = routing();
    let list = "/providers/anthropic/accounts/order";
    open(&mut rt, list);
    let second = value(&rt, &format!("{list}/1"));
    type_over(&mut rt, &second, "Not An Account");
    rt.update(|s, tx| go(s, pane_id(s), Page::Module(MODULE.into()), tx));
    settle(&mut rt, 4);
    enter(&mut rt, "settings-fix-count");
    assert!(
        eventually(&mut rt, |rt| focused(rt, &second)),
        "Fix focuses the item on its list's page, not the page it is on: {:?}",
        page(&rt)
    );
    type_over(&mut rt, &second, "ops");
    assert_eq!(
        plan(&rt, &everywhere()),
        Some(json!([
            {"layer":"user", "module_id":MODULE, "path":list, "set":["work", "ops"]}
        ]))
    );
}

/// The top-level account order keeps its own page and changes only
/// itself, and the top-level limits still draw the table their mark joins
/// with Streaming.
#[test]
fn settings_the_top_level_order_and_table_keep_their_own_pages() {
    let mut rt = routing();
    let pane = pane_id(&rt.state);
    let list = "/accounts/order";
    let opener = value(&rt, list);
    enter(&mut rt, &opener);
    assert_eq!(page(&rt), Page::Values(MODULE.into(), list.into()));
    let first = value(&rt, "/accounts/order/0");
    assert!(
        eventually(&mut rt, |rt| text_of(rt, &first).as_deref()
            == Some("global-a")),
        "the page reads the top-level order"
    );
    let add = value(&rt, list);
    click_on(&mut rt, &add);
    let item = sheet_value(&mut rt, 0);
    type_over(&mut rt, &item, "global-c");
    push(&mut rt, Key::Enter);
    let added = value(&rt, "/accounts/order/2");
    wait_for(&mut rt, |rt| focused(rt, &added));
    alt(&mut rt, Key::Up);
    assert_eq!(
        plan(&rt, &everywhere()),
        Some(json!([
            {"layer":"user", "module_id":MODULE, "path":list,
                "set":["global-a", "global-c", "global-b"]}
        ]))
    );
    open(&mut rt, "/limits");
    assert!(
        eventually(&mut rt, |rt| rect_of(
            rt,
            &format!("settings-table-rows-{pane}-/limits")
        )
        .is_some()
            && shows(rt, "xai/grok~4")),
        "the top-level limits draw their table"
    );
}
