//! The Routing page, drawn over the routing provider's own schemas as a
//! window shows them: the live capture Routing serves now
//! (`fixtures/route-settings-schema-v1.2/served.json`) and the older census
//! capture (`fixtures/settings-census/striatum.schema.json`), whose global
//! pay-per-token fallback is the setting these guards are for. Which module
//! routes comes only from the catalog; the module's label never says.

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::depth::{self, Depth};
use alfonso_core::panes::settings::routing as rules_routing;
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::settings::{DraftKey, Level, Schema};

use super::edits::{enter, value, wait_for};
use super::nested::{click_on, eventually, shows};
use super::*;
use crate::panes::settings::pages::{FormLine, page_lines};
use crate::shown::Shown;

const MODULE: &str = sample::READER;
const FALLBACK: &str = rules_routing::GLOBAL_FALLBACK;

fn schema_of(raw: &str) -> Schema {
    let raw: Value = serde_json::from_str(raw).unwrap();
    decode_schema(
        json!({"module_id": MODULE, "schema_digest": "routing", "schema": raw})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

/// The schema Routing serves now.
fn served() -> Schema {
    schema_of(include_str!(
        "../../../fixtures/route-settings-schema-v1.2/served.json"
    ))
}

/// The older schema, with the global fallback switch.
fn census() -> Schema {
    schema_of(include_str!(
        "../../../fixtures/settings-census/striatum.schema.json"
    ))
}

/// A catalog listing the sample module under a label that says nothing
/// about routing, providing `routing/v1` when `routes`.
fn catalog(routes: bool) -> ModuleNames {
    let provides: Vec<&str> = if routes {
        vec!["routing/v1"]
    } else {
        Vec::new()
    };
    let list = serde_json::from_value(json!({"generation": 1, "modules": [{
        "module_id": MODULE, "display_name": "Sample reader", "ready": true, "roles": [],
        "control_ops": [], "nonce_verified": true,
        "capabilities": {"provides": provides, "requires": [], "must_never_reach": []}
    }]}))
    .unwrap();
    ModuleNames::from_catalog(&list)
}

/// The module's page at Everywhere, read as the daemon answers, with the
/// catalog read as `names` says; None is before any catalog read.
fn open(schema: Schema, user: Value, names: Option<ModuleNames>) -> Runtime<App> {
    let mut rt = window();
    let install = move |s: &mut App| {
        sample::install(s, sample::with_user(schema.clone(), user.clone()));
    };
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module(MODULE.into()));
        if let Some(names) = names {
            s.data.apply_module_names(names);
        }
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

/// Whether the first window shows the sheet that adds an account.
fn adding_an_account(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(crate::dialog::Dialog::AccountPick(_))
    ) && shows(rt, "Add an account")
}

/// Add account… on an empty preferred order opens the sheet that adds an
/// account and changes nothing: no empty entry, no edit, no plan. Cancel
/// and Escape each close it with the draft as it was, and give the
/// keyboard back to Add account….
#[test]
fn settings_guard_account_add_is_not_an_order_entry() {
    let path = "/accounts/order";
    let mut rt = open(
        served(),
        json!({"accounts":{"order":[]}}),
        Some(catalog(true)),
    );
    rt.update(|s, tx| go(s, pane_id(s), Page::Values(MODULE.into(), path.into()), tx));
    let add = value(&rt, path);
    wait_for(&mut rt, |rt| {
        shows(rt, "Add account…") && rect_of(rt, &add).is_some()
    });
    assert_eq!(super::edits::action_at(&rt, path), None);
    let drafts = rt.state.data.settings.drafts.clone();
    enter(&mut rt, &add);
    settle(&mut rt, 3);
    assert!(adding_an_account(&rt), "Add must have opened");
    assert_eq!(
        super::edits::action_at(&rt, path),
        None,
        "no account chosen"
    );
    assert!(sent_plans(&rt).is_empty());
    assert_eq!(
        rt.state
            .data
            .settings
            .drafts
            .get(&everywhere())
            .and_then(|d| d.change_at(path)),
        None,
        "pending account before any choice"
    );

    for escape in [false, true] {
        if escape {
            enter(&mut rt, &add);
            wait_for(&mut rt, adding_an_account);
            push(&mut rt, Key::Escape);
        } else {
            click_on(&mut rt, crate::panes::settings::account_pick::CANCEL);
        }
        wait_for(&mut rt, |rt| !adding_an_account(rt));
        wait_for(&mut rt, |rt| focused(rt, &add));
        let closed = if escape { "Escape" } else { "Cancel" };
        assert_eq!(
            rt.state.data.settings.drafts, drafts,
            "{closed} kept the draft as it was"
        );
        assert_eq!(super::edits::action_at(&rt, path), None, "{closed}");
        assert!(sent_plans(&rt).is_empty(), "{closed}");
    }
}

#[test]
fn only_the_open_account_order_reads_names_and_search_ends_its_visit() {
    let path = "/providers/anthropic/accounts/order";
    let mut rt = open(
        served(),
        json!({"providers":{"anthropic":{"accounts":{"order":["work"]}}}}),
        Some(catalog(true)),
    );
    let requests = |rt: &Runtime<App>| {
        calls(rt)
            .iter()
            .filter_map(|request| match request {
                Request::AccountChoices(call) => Some((
                    call.visit,
                    call.page.path.clone(),
                    call.page.provider.clone(),
                )),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(requests(&rt).is_empty());
    rt.update(|s, tx| go(s, pane_id(s), Page::Values(MODULE.into(), path.into()), tx));
    wait_for(&mut rt, |rt| !requests(rt).is_empty());
    let initial = requests(&rt);
    assert_eq!(initial.len(), 1);
    assert_eq!(initial[0].1, path);
    assert_eq!(initial[0].2.as_deref(), Some("anthropic"));
    rt.update(|s, _| views_mut(s, crate::state::FIRST).search = "account".into());
    settle(&mut rt, 3);
    assert_eq!(requests(&rt), initial);
    rt.update(|s, _| views_mut(s, crate::state::FIRST).search = Default::default());
    wait_for(&mut rt, |rt| requests(rt).len() > 1);
    let next = requests(&rt);
    assert_eq!(next.len(), 2);
    assert!(next[1].0 > initial[0].0);
    assert_eq!(next[1].1, path);
    assert_eq!(next[1].2.as_deref(), Some("anthropic"));
    assert!(draft_plan(&rt).is_none());
}

/// Everything the draft would send for review, as `config.plan` writes
/// its edits; None when it would send nothing.
fn draft_plan(rt: &Runtime<App>) -> Option<Value> {
    let (_, edits) = rt.state.data.settings.draft_plan_inputs(&everywhere())?;
    Some(serde_json::to_value(edits).unwrap())
}

/// Every `config.plan` request the window sent, by its edits.
fn sent_plans(rt: &Runtime<App>) -> Vec<Value> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::LevelPlan { edits, .. } => Some(serde_json::to_value(edits).unwrap()),
            _ => None,
        })
        .collect()
}

/// A press staging `action` at `path`, through every check a drawn
/// control's press meets.
fn press_edit(rt: &mut Runtime<App>, path: &str, action: EditAction) {
    let path = path.to_owned();
    rt.update(move |s, tx| stage(s, tx.window_key(), &everywhere(), &path, action));
    settle(rt, 2);
}

/// The lines of the window's module page, by what each shows.
fn lines(rt: &Runtime<App>) -> Vec<depth::Line> {
    let (_, lines) = page_lines(&rt.state, crate::state::FIRST).expect("a module page");
    lines.iter().map(FormLine::identity).collect()
}

fn older_user() -> Value {
    json!({"accounts": {"metered_fallback": true, "order": ["work"]}})
}

/// Before the catalog is read nothing says which module routes, so the
/// older global fallback shows its value without a control, and no press
/// on it or on its group brings it into a draft. A sibling in the same
/// group is changed and reviewed as usual, alone.
#[test]
fn routing_cold_start_on_the_older_schema_never_offers_or_plans_the_global_fallback() {
    let mut rt = open(census(), older_user(), None);
    assert!(
        eventually(&mut rt, |rt| shows(rt, rules_routing::FALLBACK_READ_ONLY)),
        "the row says why it can't be changed"
    );
    assert!(rect_of(&rt, &value(&rt, FALLBACK)).is_none(), "no switch");
    assert!(
        !shows(&rt, "Older pay-per-token setting"),
        "no Routing page"
    );
    press_edit(&mut rt, FALLBACK, EditAction::Set(json!(false)));
    press_edit(
        &mut rt,
        "/accounts",
        EditAction::Set(json!({"metered_fallback": false, "order": ["work"]})),
    );
    press_edit(&mut rt, "/accounts", EditAction::Remove);
    assert_eq!(draft_plan(&rt), None);
    press_edit(
        &mut rt,
        "/accounts/order",
        EditAction::Set(json!(["personal", "work"])),
    );
    enter(&mut rt, review::REVIEW);
    wait_for(&mut rt, |rt| !sent_plans(rt).is_empty());
    assert_eq!(
        sent_plans(&rt),
        [
            json!([{"layer":"user", "module_id":MODULE, "path":"/accounts/order",
            "set":["personal", "work"]}])
        ]
    );
}

/// The routing provider's page never offers the older global fallback: a
/// note names it, and its Remove is a reviewed change. Once the provider
/// is lost on a catalog change, the module's own page shows the setting
/// without a control, nothing sets it, and the removal is held back from
/// review while an edit beside it is still made.
#[test]
fn routing_provider_loss_on_the_older_schema_holds_the_removal_and_never_sets_the_fallback() {
    let mut rt = open(census(), older_user(), Some(catalog(true)));
    let pane = pane_id(&rt.state);
    assert!(
        eventually(&mut rt, |rt| shows(
            rt,
            "Older pay-per-token setting for all providers: On. Choose this separately for each provider under Providers."
        )),
        "the Routing page names the stored setting"
    );
    assert!(!shows(&rt, rules_routing::FALLBACK_READ_ONLY));
    assert!(!lines(&rt).contains(&depth::Line::Field(FALLBACK.into())));
    press_edit(&mut rt, FALLBACK, EditAction::Set(json!(false)));
    assert_eq!(draft_plan(&rt), None, "not even the provider sets it");
    click_on(&mut rt, &routing::fallback_key(pane));
    assert_eq!(
        draft_plan(&rt),
        Some(json!([{"layer":"user", "module_id":MODULE, "path":FALLBACK, "remove":true}]))
    );
    assert!(eventually(&mut rt, |rt| shows(
        rt,
        rules_routing::FALLBACK_REMOVED_IN_DRAFT
    )));

    // While the modules are only listed again the page stands as it was, and
    // a list without a provider changes it.
    rt.update(|s, _| Shown::apply(&mut s.data.module_names, ModuleNames::forget_providers));
    settle(&mut rt, 3);
    assert!(!shows(&rt, rules_routing::FALLBACK_READ_ONLY));
    assert!(shows(&rt, rules_routing::FALLBACK_REMOVED_IN_DRAFT));
    rt.update(|s, _| s.data.apply_module_names(catalog(false)));
    assert!(eventually(&mut rt, |rt| shows(
        rt,
        rules_routing::FALLBACK_READ_ONLY
    )));
    assert!(
        shows(&rt, rules_routing::FALLBACK_HELD),
        "the foot says why the draft can't be reviewed"
    );
    assert!(rect_of(&rt, &value(&rt, FALLBACK)).is_none());
    press_edit(&mut rt, FALLBACK, EditAction::Set(json!(true)));
    press_edit(
        &mut rt,
        "/accounts/order",
        EditAction::Set(json!(["personal", "work"])),
    );
    assert_eq!(
        draft_plan(&rt),
        Some(json!([
            {"layer":"user", "module_id":MODULE, "path":FALLBACK, "remove":true},
            {"layer":"user", "module_id":MODULE, "path":"/accounts/order", "set":["personal", "work"]}
        ])),
        "the sibling is changed, the fallback is never set"
    );
    click_on(&mut rt, review::REVIEW);
    settle(&mut rt, 3);
    assert_eq!(sent_plans(&rt), Vec::<Value>::new(), "nothing is planned");
}

/// Routing's page, by the catalog's word only: the account defaults
/// first, then tasks, providers, models and runners, then limits, every
/// other section after them. Simple links on to the rules and Spending.
#[test]
fn the_routing_page_starts_with_defaults_then_its_rules_and_simple_links_onward() {
    let mut rt = open(served(), json!({}), Some(catalog(true)));
    let pane = pane_id(&rt.state);
    wait_for(&mut rt, |rt| shows(rt, rules_routing::RULES_HEADING));
    let shown = lines(&rt);
    assert_eq!(shown[0], depth::Line::Heading("/accounts".into()));
    let at = |line: depth::Line| shown.iter().position(|shown| *shown == line).unwrap();
    let rules = at(depth::Line::Heading(String::new()));
    let order: Vec<usize> = ["/consumers", "/providers", "/models", "/runners"]
        .into_iter()
        .map(|path| at(depth::Line::Field(path.into())))
        .collect();
    assert!(rules < order[0] && order.is_sorted(), "{shown:?}");
    assert!(order[3] < at(depth::Line::Heading("/concurrency".into())));
    for title in ["Tasks", "Providers", "Models", "Runners", "Limits"] {
        assert!(shows(&rt, title), "{title}");
    }
    assert!(!shows(&rt, rules_routing::RULES_LINK));

    rt.update(|s, tx| pick_depth(s, pane, Depth::Simple, tx));
    let rules_link = routing::link_key(pane, routing::Link::Rules);
    wait_for(&mut rt, |rt| rect_of(rt, &rules_link).is_some());
    assert!(shows(&rt, rules_routing::SPENDING_LINK));
    assert!(rect_of(&rt, &routing::link_key(pane, routing::Link::Spending)).is_some());
    enter(&mut rt, &rules_link);
    wait_for(&mut rt, |rt| {
        rt.state.panes.settings.depth == Some(Depth::Advanced)
    });
}

/// The same module with no provider known gets no Routing page: its own
/// sections in its own order, its loose settings first.
#[test]
fn without_a_provider_no_module_gets_the_routing_page() {
    for names in [None, Some(catalog(false))] {
        let mut rt = open(served(), json!({}), names);
        wait_for(&mut rt, |rt| {
            page_lines(&rt.state, crate::state::FIRST).is_some()
        });
        assert_eq!(lines(&rt)[0], depth::Line::Heading(String::new()));
        assert!(!shows(&rt, rules_routing::RULES_HEADING));
        assert!(!shows(&rt, "Tasks"));
    }
}

/// Tasks routing knows show their names beside their exact ids; any other
/// keeps its exact dotted name, never a made-up one.
#[test]
fn routing_tasks_show_known_names_and_exact_ids() {
    let user = json!({"consumers": {
        "prefrontal.mason": {}, "prefrontal.sidekick": {}, "fixture-standalone": {}
    }});
    let mut rt = open(served(), user.clone(), Some(catalog(true)));
    rt.update(|s, tx| {
        go(
            s,
            pane_id(s),
            Page::Values(MODULE.into(), "/consumers".into()),
            tx,
        )
    });
    assert!(eventually(&mut rt, |rt| shows(rt, "Delegated work")));
    for words in [
        "Research",
        "prefrontal.mason",
        "prefrontal.sidekick",
        "fixture-standalone",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let mut rt = open(served(), user, Some(catalog(false)));
    rt.update(|s, tx| {
        go(
            s,
            pane_id(s),
            Page::Values(MODULE.into(), "/consumers".into()),
            tx,
        )
    });
    assert!(eventually(&mut rt, |rt| shows(rt, "prefrontal.mason")));
    assert!(!shows(&rt, "Delegated work"));
}

/// A model's task list says what it holds and what it does, apart:
/// explicit empty allows no task, and its reset leaves the provider's
/// nonempty list, as the page said before the reset.
#[test]
fn a_models_task_list_shows_its_own_part_and_its_effect_apart() {
    let list = "/models/anthropic~1claude-opus/only_for";
    let user = json!({
        "providers": {"anthropic": {"only_for": ["chat"]}},
        "models": {"anthropic/claude-opus": {"only_for": []}}
    });
    let mut rt = open(served(), user, Some(catalog(true)));
    rt.update(|s, tx| go(s, pane_id(s), Page::Values(MODULE.into(), list.into()), tx));
    assert!(eventually(&mut rt, |rt| shows(rt, "Set to an empty list.")));
    assert!(shows(
        &rt,
        "This list allows no task, even one that asks for it by name."
    ));
    assert!(shows(
        &rt,
        "Without this list, the anthropic rule applies: it allows only chat."
    ));
    press_edit(&mut rt, list, EditAction::Remove);
    assert!(eventually(&mut rt, |rt| shows(
        rt,
        "Not set for this model, so the anthropic rule applies."
    )));
    assert!(shows(&rt, "This list allows only chat."));
}

/// The route key `openai/gpt/xhigh` under a shorter model key that sets
/// its own list: the page names that key as the rule it falls back to, and
/// a reviewed Remove of the narrower list leaves that intermediate list,
/// never the provider's or a near prefix's.
#[test]
fn removing_a_narrower_task_list_restores_the_intermediate_one_on_its_page() {
    let list = "/models/openai~1gpt~1xhigh/only_for";
    let user = json!({
        "providers": {"openai": {"only_for": ["chat"]}},
        "models": {
            "openai/gp": {"only_for": ["near"]},
            "openai/gpt": {"only_for": ["prefrontal.sidekick"]},
            "openai/gpt/xhigh": {"only_for": ["prefrontal.mason"]}
        }
    });
    let mut rt = open(served(), user, Some(catalog(true)));
    rt.update(|s, tx| go(s, pane_id(s), Page::Values(MODULE.into(), list.into()), tx));
    assert!(eventually(&mut rt, |rt| shows(
        rt,
        "This list allows only Delegated work (prefrontal.mason)."
    )));
    assert!(shows(
        &rt,
        "Without this list, the openai/gpt rule applies: it allows only Research (prefrontal.sidekick)."
    ));
    press_edit(&mut rt, list, EditAction::Remove);
    assert_eq!(
        draft_plan(&rt),
        Some(json!([{"layer":"user", "module_id":MODULE, "path":list, "remove":true}]))
    );
    assert!(eventually(&mut rt, |rt| shows(
        rt,
        "Not set for this model, so the openai/gpt rule applies."
    )));
    assert!(shows(
        &rt,
        "This list allows only Research (prefrontal.sidekick)."
    ));
    assert!(!shows(&rt, "allows only near") && !shows(&rt, "allows only chat"));
}

/// Removing the list for gpt-x/xhigh restores gpt-x's exclusions, not the
/// provider's. An empty list on the variant would instead block nothing.
#[test]
fn a_variant_removal_previews_the_same_model_exclusion_that_takes_over() {
    let path = "/models/openai~1gpt-x~1xhigh/not_for";
    let user = json!({
        "providers": {"openai": {"not_for": ["other.task"]}},
        "models": {
            "openai/gpt-x": {"not_for": ["my.task"]},
            "openai/gpt-x/xhi": {"not_for": ["near.task"]},
            "openai/gpt-x/xhigh": {"not_for": []}
        }
    });
    let mut rt = open(served(), user, Some(catalog(true)));
    rt.update(|s, tx| go(s, pane_id(s), Page::Values(MODULE.into(), path.into()), tx));
    let facts = |rt: &Runtime<App>| routing::list_lines(&rt.state, &everywhere(), path);
    let before = facts(&rt);
    assert!(
        before.iter().any(|line| line.contains("my.task")),
        "before removal: {before:?}"
    );
    assert!(before.iter().all(|line| !line.contains("other.task")
        && !line.contains("near.task")
        && !line.contains("unknown")));
    press_edit(&mut rt, path, EditAction::Remove);
    assert_eq!(
        draft_plan(&rt),
        Some(json!([{"layer":"user", "module_id":MODULE, "path":path, "remove":true}]))
    );
    let after = facts(&rt);
    assert!(
        after.iter().any(|line| line.contains("my.task")),
        "after removal: {after:?}"
    );
    assert!(
        after
            .iter()
            .all(|line| !line.contains("other.task") && !line.contains("near.task"))
    );
    assert!(sent_plans(&rt).is_empty());
}

/// A provider's own account setting left unset says which setting it
/// follows and that setting's value, as the schema declares; the older
/// schema declares none, so no such line is drawn there.
#[test]
fn an_unset_provider_account_setting_says_what_it_follows() {
    let user = json!({"accounts": {"strategy": "hybrid"}, "providers": {"anthropic": {}}});
    let entry = "/providers/anthropic";
    for (schema, follows) in [(served(), true), (census(), false)] {
        let mut rt = open(schema, user.clone(), Some(catalog(true)));
        rt.update(|s, tx| {
            go(
                s,
                pane_id(s),
                Page::Values(MODULE.into(), "/providers".into()),
                tx,
            )
        });
        let toggle = value(&rt, entry);
        enter(&mut rt, &toggle);
        assert!(eventually(&mut rt, |rt| shows(rt, "Allow paid credits")));
        assert_eq!(
            shows(&rt, "Not set here, so it follows"),
            follows,
            "follows only where the schema says"
        );
        if follows {
            assert!(shows(&rt, "Keep conversations, spread new ones"));
        }
    }
}
