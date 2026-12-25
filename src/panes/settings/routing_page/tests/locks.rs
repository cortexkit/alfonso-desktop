//! The page's draft and Settings' own draft of the same settings: only one
//! holds a change at a time, and the other's controls say so.

use alfonso_core::panes::settings::editing::ListEdit;
use alfonso_core::panes::settings::editing::complete_add::{Add, Place};
use alfonso_core::wire::settings::decode_schema;

use super::super::super::add_form::{self, AddFailure};
use super::super::super::{account_pick, change, sheet};
use super::*;

const HEADS: &str = "/head_agents";
/// The tasks one model may not do, a list this computer's own settings set.
const BLOCKED: &str = "/models/openai~1gpt-6.1-terra/not_for";
const ORDER: &str = "/accounts/order";

fn list_page(path: &str) -> Page {
    Page::Values(module().into(), path.into())
}

fn on_page(rt: &mut Runtime<App>, page: Page) {
    in_window(rt, FIRST, move |s, tx| {
        let pane = settings_pane(s, FIRST).unwrap();
        go(s, pane, page, tx);
    });
}

fn settings_draft(rt: &Runtime<App>) -> bool {
    rt.state
        .data
        .settings
        .drafts
        .get(&super::super::key())
        .is_some_and(|draft| !draft.is_empty())
}

#[test]
fn the_pages_draft_turns_advanced_off_on_its_nested_pages_too() {
    let mut rt = read();
    show_tab(&mut rt, Tab::Advanced);
    let control = fields::control_key(pane(&rt, FIRST), STRATEGY);
    assert!(works(&rt, &control));
    assert!(!says(&rt, words::FINISH_ON_TABS));

    // The first press counts, before routing has answered it.
    show_tab(&mut rt, Tab::Tasks);
    press_never(&mut rt, FIRST);
    show_tab(&mut rt, Tab::Advanced);
    for answered in [false, true] {
        if answered {
            answer(&mut rt, &sample(PAGE_CHANGE));
        }
        assert!(says(&rt, words::FINISH_ON_TABS));
        assert!(!draws(&rt, &control), "the row shows its value alone");
        assert!(!stage(&mut rt, FIRST, STRATEGY, json!("sticky")));
    }
    on_page(&mut rt, list_page(HEADS));
    assert!(says(&rt, words::FINISH_ON_TABS));
    assert!(!stage(&mut rt, FIRST, HEADS, json!(["head"])));

    let changed = |s: &mut App| {
        change(s, FIRST, &super::super::key(), |forms| {
            (forms.stage(HEADS, EditAction::Set(json!(["head"]))), true)
        })
    };
    rt.update(move |s, _| assert!(changed(s).is_none()));
    assert!(!settings_draft(&rt));

    // A workspace's settings are another draft.
    let workspace = Level::Workspace("W".into());
    let key = DraftKey::new(module(), workspace.clone());
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        set_level(s, window, workspace);
        assert!(super::super::super::editable(s, FIRST, &key));
    });
}

/// A sheet that was open when the page's draft took a change says so, adds
/// nothing, and works again once the draft is gone.
#[test]
fn an_open_add_sheet_waits_for_the_pages_draft() {
    let mut rt = read();
    open_b(&mut rt, routing_module());
    on_page(&mut rt, list_page(BLOCKED));
    in_window(&mut rt, FIRST, |s, tx| {
        let pane = settings_pane(s, FIRST).unwrap();
        let opener = fields::control_key(pane, BLOCKED);
        let place = Place::List(BLOCKED);
        assert!(sheet::open(s, FIRST, BLOCKED, place, opener, tx));
    });
    let mut form = None;
    rt.update(|s, _| form = add_form::open(s, FIRST, BLOCKED, Place::List(BLOCKED)));
    let form = form.expect("the form opens");
    // What the sheet says over its buttons.
    let sheet_says = |rt: &Runtime<App>| {
        let said = rt.elements().into_iter().find(|e| {
            let key = e.key.as_deref().unwrap_or_default();
            !e.exiting && key.starts_with("settings-add-said-")
        });
        said.and_then(|said| said.label)
            .map(|said| said.to_string())
    };
    assert_eq!(sheet_says(&rt), None);
    let add = || Add::Item {
        list: BLOCKED,
        value: Some(json!("prefrontal.sidekick")),
    };

    press_never(&mut rt, B);
    assert_eq!(sheet_says(&rt).as_deref(), Some(words::FINISH_ON_TABS));
    let refused = form.clone();
    rt.update(move |s, _| {
        assert_eq!(
            add_form::commit(s, FIRST, &refused, add()),
            Err(AddFailure::Stale)
        );
    });
    assert!(!settings_draft(&rt));

    rt.update(|s, _| presses::discard(s, B));
    settle(&mut rt, 3);
    assert_eq!(sheet_says(&rt), None);
    rt.update(move |s, _| assert!(add_form::commit(s, FIRST, &form, add()).is_ok()));
    assert!(settings_draft(&rt));
}

/// A setting whose keys are models, which the dialog for models adds to.
/// The module has none today, so the test adds one to its schema.
const LIMITS: &str = "/output_limits";

/// Settings read again: an order of accounts, and a limit for one model.
fn read_order_and_limits(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let schema = s.data.settings.schemas[module()].clone().unwrap();
        let mut raw = schema.raw;
        raw["properties"]["output_limits"] = json!({
            "type": "object", "title": "Output limits",
            "x-ck-key-kind": "model_ref", "x-ck-layers": ["user"],
            "patternProperties": {"^.+$": {"type": "integer", "default": 4096}}
        });
        let served = json!({"module_id": module(), "schema_digest": "served", "schema": raw});
        let schema = decode_schema(served.to_string().as_bytes()).unwrap();
        let own = json!({
            "accounts": {"order": ["work"]},
            "output_limits": {"openai/gpt-6.1-terra": 2048}
        });
        settings_sample::install(s, settings_sample::with_user(schema, own));
    });
    settle(rt, 3);
}

/// Every press on an order of accounts goes by the same check. It is
/// taken here as long as the page's draft is empty.
#[test]
fn an_account_order_takes_nothing_while_the_pages_draft_holds_a_change() {
    let mut rt = read();
    read_order_and_limits(&mut rt);
    let append = |rt: &mut Runtime<App>| {
        let mut took = false;
        rt.update(|s, _| {
            let drawn = account_pick::Drawn::now(s, &super::super::key(), ORDER);
            let drawn = drawn.expect("the page shows the order");
            took = drawn.edit(s, FIRST, ListEdit::Append(json!("personal")));
        });
        settle(rt, 3);
        took
    };
    on_page(&mut rt, list_page(ORDER));
    assert!(append(&mut rt));
    assert!(settings_draft(&rt));
    rt.update(|s, _| s.data.settings.drafts.clear());

    on_page(&mut rt, routing_module());
    refresh(&mut rt);
    press_never(&mut rt, FIRST);
    on_page(&mut rt, list_page(ORDER));
    assert!(!append(&mut rt));
    assert!(!settings_draft(&rt));
}

/// While the page's draft holds a change, the dialogs that add an account
/// and a model say to save or discard it first, as the Add sheet does.
#[test]
fn the_account_and_the_model_dialog_wait_for_the_pages_draft() {
    type Open = fn(&mut App);
    let dialogs: [(&str, &str, Open); 2] = [
        (ORDER, account_pick::LOCKED, |s| {
            account_pick::scene(s, &super::super::key(), ORDER, None);
        }),
        (LIMITS, "settings-model-locked", |s| {
            super::super::super::models::scene_picker(s, super::super::key(), LIMITS, "");
        }),
    ];
    for (path, line, open) in dialogs {
        let mut rt = read();
        read_order_and_limits(&mut rt);
        open_b(&mut rt, routing_module());
        on_page(&mut rt, list_page(path));
        rt.update(move |s, _| open(s));
        settle(&mut rt, 3);
        let opened = |rt: &Runtime<App>| rt.state.windows.get(FIRST).dialog.is_some();
        assert!(opened(&rt) && !draws(&rt, line), "{path}");
        press_never(&mut rt, B);
        assert!(opened(&rt) && draws(&rt, line), "{path}");
        rt.update(|s, _| presses::discard(s, B));
        settle(&mut rt, 3);
        assert!(opened(&rt) && !draws(&rt, line), "{path}");
    }
}

#[test]
fn settings_own_draft_turns_the_four_tabs_off_and_stays_live_itself() {
    let mut rt = read();
    open_b(&mut rt, routing_module());
    show_tab(&mut rt, Tab::Advanced);
    assert!(stage(&mut rt, FIRST, STRATEGY, json!("sticky")));
    assert!(works(&rt, super::super::super::review::DISCARD));
    show_tab(&mut rt, Tab::Models);
    assert!(says(&rt, words::FINISH_IN_ADVANCED));
    for which in [FIRST, B] {
        rt.update(move |s, _| assert!(!presses::press(s, which, &never(), By::Press)));
    }
    assert!(!holds(&rt));
    show_tab(&mut rt, Tab::Advanced);
    click_on(&mut rt, super::super::super::review::DISCARD);
    show_tab(&mut rt, Tab::Models);
    assert!(!says(&rt, words::FINISH_IN_ADVANCED));

    // A value still to be fixed is a draft as well.
    show_tab(&mut rt, Tab::Advanced);
    rt.update(|s, _| {
        let target = fields::target(s, &super::super::key(), "/accounts/max_hold");
        super::super::super::act(s, FIRST, &target, |forms| {
            forms.type_value("/accounts/max_hold", "soon");
        });
    });
    rt.update(|s, _| assert!(!presses::press(s, B, &never(), By::Press)));
    rt.update(|s, _| s.data.settings.drafts.clear());

    // The draft of a project isn't one of these settings.
    hold_at(&mut rt, Level::Project("P".into()));
    press_never(&mut rt, B);
    assert!(holds(&rt));
}
