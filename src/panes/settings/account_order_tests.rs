//! A preferred account order's own page on the Routing page, and the sheet
//! that adds an account to it, over the schema Routing serves now
//! (`fixtures/route-settings-schema-v1.2/served.json`) and Routing's
//! recorded account lists (`fixtures/route-account-choices-v1`). Which
//! module routes comes only from the catalog.

use std::path::Path;

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::routing::{accounts as named, order_words};
use alfonso_core::wire::account_choices::Failure;
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::settings::{DraftKey, Level, Schema};
use subc_client_rs::CallError;

use super::edits::{enter, focus, value, wait_for};
use super::nested::{click_on, label_of, shows};
use super::*;
use crate::dialog::Dialog;
use crate::panes::settings::account_pick;
use crate::panes::settings::fields::order;
use crate::source::settings_reads::accounts::{self as reads, Call};

const MODULE: &str = sample::READER;
const OTHER: &str = "other-routing";
const GLOBAL: &str = "/accounts/order";
const ANTHROPIC: &str = "/providers/anthropic/accounts/order";
const ACCOUNT_A: &str = "acct-anthropic-a";
const ACCOUNT_B: &str = "acct-anthropic-b";
const API_KEY: &str = "apikey:anthropic:example";

fn served() -> Schema {
    let raw: Value = serde_json::from_str(include_str!(
        "../../../fixtures/route-settings-schema-v1.2/served.json"
    ))
    .unwrap();
    decode_schema(
        json!({"module_id": MODULE, "schema_digest": "routing", "schema": raw})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

/// A catalog listing `modules`, each running, verified and ready, with a
/// label that says nothing about routing; those marked true provide
/// `routing/v1`.
fn catalog_of(modules: &[(&str, bool)]) -> ModuleNames {
    let modules: Vec<Value> = modules
        .iter()
        .map(|(id, routes)| {
            let provides: Vec<&str> = if *routes { vec!["routing/v1"] } else { vec![] };
            json!({
                "module_id": id, "display_name": "Sample reader", "ready": true, "roles": [],
                "control_ops": [], "nonce_verified": true,
                "capabilities": {"provides": provides, "requires": [], "must_never_reach": []}
            })
        })
        .collect();
    let list = serde_json::from_value(json!({"generation": 1, "modules": modules})).unwrap();
    ModuleNames::from_catalog(&list)
}

/// The sample module alone, providing routing.
fn routing() -> ModuleNames {
    catalog_of(&[(MODULE, true)])
}

/// The sample module and another both claim routing, so neither provides
/// it: the sample only declares it.
fn two_claim() -> ModuleNames {
    catalog_of(&[(MODULE, true), (OTHER, true)])
}

/// The module's page at Everywhere, read as the daemon answers, with the
/// catalog read as `names` says; None is before any catalog read.
fn open(user: Value, names: Option<ModuleNames>) -> Runtime<App> {
    let mut rt = window();
    let schema = served();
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

fn recording(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/route-account-choices-v1")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// A recorded success body, `{"result": …}`, as Routing sent it.
fn body(name: &str) -> Result<Vec<u8>, Failure> {
    Ok(serde_json::to_vec(&recording(name)["reply"]).unwrap())
}

/// A recorded refusal, as the call would have failed with it.
fn refusal(name: &str) -> Result<Vec<u8>, Failure> {
    let error =
        CallError::Module(serde_json::from_value(recording(name)["refusal"].clone()).unwrap());
    Err(Failure::of_call(&error))
}

/// Every read of Routing's accounts the window asked for, in order.
fn account_calls(rt: &Runtime<App>) -> Vec<Call> {
    calls(rt)
        .iter()
        .filter_map(|request| match request {
            Request::AccountChoices(call) => Some(call.clone()),
            _ => None,
        })
        .collect()
}

/// Answers the latest read with `reply`, as the routing provider sent it.
fn answer(rt: &mut Runtime<App>, reply: Result<Vec<u8>, Failure>) {
    let call = account_calls(rt).pop().expect("a read was asked for");
    rt.update(move |s, _| match reply {
        Ok(bytes) => reads::answer(&mut s.data, &call, MODULE, Ok(&bytes)),
        Err(failure) => reads::answer(&mut s.data, &call, MODULE, Err(failure)),
    });
    settle(rt, 3);
}

/// Goes to the order at `path` and waits for its first read.
fn visit(rt: &mut Runtime<App>, path: &str) {
    let before = account_calls(rt).len();
    let page = Page::Values(MODULE.into(), path.into());
    rt.update(|s, tx| go(s, pane_id(s), page, tx));
    wait_for(rt, |rt| account_calls(rt).len() > before);
}

/// Opens the sheet from the page's Add account… and waits for its read.
fn open_sheet(rt: &mut Runtime<App>, path: &str) {
    let before = account_calls(rt).len();
    let add = value(rt, path);
    enter(rt, &add);
    wait_for(rt, |rt| sheet_open(rt) && account_calls(rt).len() > before);
}

fn sheet_open(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::AccountPick(_))
    )
}

/// Everything the draft would send for review, as `config.plan` writes
/// its edits; None when it would send nothing.
fn plan(rt: &Runtime<App>) -> Option<Value> {
    let (_, edits) = rt.state.data.settings.draft_plan_inputs(&everywhere())?;
    Some(serde_json::to_value(edits).unwrap())
}

fn set(path: &str, ids: &[&str]) -> Value {
    json!([{"layer":"user", "module_id":MODULE, "path":path, "set":ids}])
}

/// Opening Add account… reads Routing's accounts again and changes nothing;
/// a press on an account only picks it; Add account then appends that exact
/// id once and the keyboard goes back to the page's Add account….
#[test]
fn add_account_reads_again_and_adds_only_the_account_picked() {
    let mut rt = open(
        json!({"providers":{"anthropic":{"accounts":{"order":["work"]}}}}),
        Some(routing()),
    );
    visit(&mut rt, ANTHROPIC);
    let pane = pane_id(&rt.state);
    let first = order::saved_key(pane, ANTHROPIC, 0);
    wait_for(&mut rt, |rt| {
        label_of(rt, &first).as_deref() == Some("1. work")
    });
    answer(&mut rt, body("provider-filter.json"));
    wait_for(&mut rt, |rt| {
        label_of(rt, &first).as_deref() == Some("1. Not listed, work")
    });
    let reads = account_calls(&rt).len();
    open_sheet(&mut rt, ANTHROPIC);
    assert_eq!(account_calls(&rt).len(), reads + 1, "Add reads again");
    assert!(shows(&rt, account_pick::LOADING));
    assert_eq!(plan(&rt), None, "opening changes nothing");
    answer(&mut rt, body("provider-filter.json"));
    let a = account_pick::row_key(ACCOUNT_A);
    wait_for(&mut rt, |rt| rect_of(rt, &a).is_some());
    assert_eq!(
        label_of(&rt, &a).as_deref(),
        Some("Example Org, Anthropic \u{b7} person-a@example.com")
    );
    click_on(&mut rt, account_pick::ADD);
    assert!(sheet_open(&rt), "nothing picked yet");
    assert_eq!(plan(&rt), None);
    click_on(&mut rt, &a);
    assert_eq!(plan(&rt), None, "a pick changes nothing");
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(plan(&rt), Some(set(ANTHROPIC, &["work", ACCOUNT_A])));
    let add = value(&rt, ANTHROPIC);
    wait_for(&mut rt, |rt| focused(rt, &add));
    // Review plans the draft as it plans any other, and reads no accounts.
    let reads = account_calls(&rt).len();
    enter(&mut rt, review::REVIEW);
    wait_for(&mut rt, |rt| {
        calls(rt)
            .iter()
            .any(|call| matches!(call, Request::LevelPlan { .. }))
    });
    assert_eq!(account_calls(&rt).len(), reads);
}

/// An account the order holds reads Already listed even when it can't be
/// used; one no sign-in of which can be used reads Unavailable. Neither can
/// be picked, and a reply of only such accounts still lists them.
#[test]
fn listed_and_unavailable_accounts_show_but_cannot_be_picked() {
    let mut rt = open(
        json!({"providers":{"anthropic":{"accounts":{"order":[ACCOUNT_A, API_KEY]}}}}),
        Some(routing()),
    );
    visit(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    open_sheet(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    let [a, b, key] = [ACCOUNT_A, ACCOUNT_B, API_KEY].map(account_pick::row_key);
    wait_for(&mut rt, |rt| {
        [&a, &b, &key]
            .into_iter()
            .all(|row| rect_of(rt, row).is_some())
    });
    assert!(!shows(&rt, account_pick::NONE_TO_ADD));
    assert!(
        label_of(&rt, &a)
            .unwrap()
            .ends_with(account_pick::ALREADY_LISTED)
    );
    assert!(label_of(&rt, &b).unwrap().ends_with(named::UNAVAILABLE));
    for row in [&a, &b, &key] {
        click_on(&mut rt, row);
    }
    click_on(&mut rt, account_pick::ADD);
    assert!(sheet_open(&rt));
    assert_eq!(plan(&rt), None);

    // Held and unusable at once, it reads Already listed.
    let mut rt = open(
        json!({"providers":{"anthropic":{"accounts":{"order":[ACCOUNT_B]}}}}),
        Some(routing()),
    );
    visit(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    open_sheet(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    wait_for(&mut rt, |rt| rect_of(rt, &b).is_some());
    let spoken = label_of(&rt, &b).unwrap();
    assert!(spoken.ends_with(account_pick::ALREADY_LISTED), "{spoken}");
    assert!(!spoken.contains(named::UNAVAILABLE), "{spoken}");
}

/// A refused read leaves the saved entries as their exact ids, keeps their
/// moves and Remove, and the sheet says it couldn't load the accounts with
/// Try again, which reads again. Nothing is written.
#[test]
fn a_refused_read_offers_try_again_and_writes_nothing() {
    let mut rt = open(
        json!({"providers":{"anthropic":{"accounts":{"order":["work", "personal"]}}}}),
        Some(routing()),
    );
    visit(&mut rt, ANTHROPIC);
    answer(&mut rt, refusal("not-ready.json"));
    let pane = pane_id(&rt.state);
    let first = order::saved_key(pane, ANTHROPIC, 0);
    wait_for(&mut rt, |rt| {
        label_of(rt, &first).as_deref() == Some("1. work")
    });
    assert!(!shows(&rt, named::NOT_LISTED));
    assert!(rect_of(&rt, &order::remove_key(pane, ANTHROPIC, 0)).is_some());
    open_sheet(&mut rt, ANTHROPIC);
    answer(&mut rt, refusal("not-ready.json"));
    wait_for(&mut rt, |rt| {
        shows(rt, account_pick::FAILED) && rect_of(rt, account_pick::RETRY).is_some()
    });
    let reads = account_calls(&rt).len();
    click_on(&mut rt, account_pick::RETRY);
    wait_for(&mut rt, |rt| account_calls(rt).len() == reads + 1);
    assert!(shows(&rt, account_pick::LOADING));
    answer(&mut rt, body("unknown-provider.json"));
    wait_for(&mut rt, |rt| shows(rt, account_pick::NONE_TO_ADD));
    assert_eq!(plan(&rt), None);
}

/// Cancel and Escape close the sheet, change nothing, and give the
/// keyboard back to the page's Add account….
#[test]
fn cancel_and_escape_close_the_sheet_back_to_add_account() {
    let mut rt = open(json!({"accounts":{"order":[]}}), Some(routing()));
    visit(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    let add = value(&rt, GLOBAL);
    let a = account_pick::row_key(ACCOUNT_A);
    for close in [Some(account_pick::CANCEL), None] {
        open_sheet(&mut rt, GLOBAL);
        answer(&mut rt, body("every-provider.json"));
        click_on(&mut rt, &a);
        match close {
            Some(cancel) => click_on(&mut rt, cancel),
            None => push(&mut rt, Key::Escape),
        }
        // The account picked and not added is asked about first.
        crate::dialog::discard::let_go(&mut rt);
        wait_for(&mut rt, |rt| !sheet_open(rt));
        wait_for(&mut rt, |rt| focused(rt, &add));
        assert_eq!(plan(&rt), None);
    }
}

/// A pick the search hides is no pick: once the search shows it again it
/// must be picked again before Add account adds anything.
#[test]
fn a_pick_the_search_hides_is_cleared() {
    let mut rt = open(json!({"accounts":{"order":[]}}), Some(routing()));
    visit(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    open_sheet(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    let a = account_pick::row_key(ACCOUNT_A);
    click_on(&mut rt, &a);
    focus(&mut rt, account_pick::SEARCH);
    push(&mut rt, Key::Text("gateway".into()));
    wait_for(&mut rt, |rt| rect_of(rt, &a).is_none());
    push(&mut rt, Key::Text("zzz".into()));
    wait_for(&mut rt, |rt| shows(rt, account_pick::NO_MATCH));
    for _ in 0.."gatewayzzz".len() {
        push(&mut rt, Key::Backspace);
    }
    wait_for(&mut rt, |rt| rect_of(rt, &a).is_some());
    push(&mut rt, Key::Enter);
    click_on(&mut rt, account_pick::ADD);
    assert!(sheet_open(&rt), "the hidden pick was cleared");
    assert_eq!(plan(&rt), None);
    focus(&mut rt, &a);
    push(&mut rt, Key::Enter);
    assert!(sheet_open(&rt), "Return on an account only picks it");
    assert_eq!(plan(&rt), None);
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(plan(&rt), Some(set(GLOBAL, &[ACCOUNT_A])));
}

/// A press held on Add account while the pick changes and changes back,
/// or held on a row's Remove while the routing provider changes and
/// changes back, does nothing; a fresh press then acts.
#[test]
fn a_press_held_across_a_change_and_back_does_nothing() {
    let mut rt = open(json!({"accounts":{"order":["work"]}}), Some(routing()));
    visit(&mut rt, GLOBAL);
    let pane = pane_id(&rt.state);
    let remove = order::remove_key(pane, GLOBAL, 0);
    let held = |rt: &mut Runtime<App>, key: &str, change: &dyn Fn(&mut Runtime<App>)| {
        wait_for(rt, |rt| rect_of(rt, key).is_some());
        let [x, y, w, h] = rect_of(rt, key).unwrap();
        let (x, y) = (x + w / 2., y + h / 2.);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.);
        change(rt);
        rt.pointer_up(x, y);
        rt.frame(0.);
        settle(rt, 2);
    };
    held(&mut rt, &remove, &|rt| {
        rt.update(|s, _| s.data.apply_module_names(two_claim()));
        settle(rt, 2);
        rt.update(|s, _| s.data.apply_module_names(routing()));
        settle(rt, 2);
    });
    assert_eq!(plan(&rt), None, "a Remove held across a provider change");
    click_on(&mut rt, &remove);
    assert_eq!(plan(&rt), Some(set(GLOBAL, &[])));
    // Losing the provider ended the visit; coming back began one, whose
    // read is out.
    answer(&mut rt, body("every-provider.json"));

    open_sheet(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    let [a, key] = [ACCOUNT_A, API_KEY].map(account_pick::row_key);
    click_on(&mut rt, &a);
    // This release never reaches Add account's own check in `confirm`: Add
    // account sits in a part keyed by the sheet's revision
    // (`FootAction::for_review`), each pick renames that part, and Rune
    // sends a release only to the path pressed, so it lands on no handler.
    // `an_add_drawn_before_the_pick_changed_and_back_adds_nothing` presses
    // the older Add account itself, to check `confirm` refuses it too.
    held(&mut rt, account_pick::ADD, &|rt| {
        focus(rt, &key);
        push(rt, Key::Text(" ".into()));
        focus(rt, &a);
        push(rt, Key::Text(" ".into()));
    });
    assert!(sheet_open(&rt));
    assert_eq!(
        plan(&rt),
        Some(set(GLOBAL, &[])),
        "an Add held across a pick"
    );
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(plan(&rt), Some(set(GLOBAL, &[ACCOUNT_A])));
}

/// Add account's own press, drawn while one account was picked, does
/// nothing once the pick has moved to another and back to the same one:
/// the read, the account, the order and the draft all read alike again,
/// but the sheet's revision has moved on. A fresh press then adds it.
#[test]
fn an_add_drawn_before_the_pick_changed_and_back_adds_nothing() {
    let mut rt = open(json!({"accounts":{"order":[]}}), Some(routing()));
    visit(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    open_sheet(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    let [a, key] = [ACCOUNT_A, API_KEY].map(account_pick::row_key);
    click_on(&mut rt, &a);
    let picked = |rt: &Runtime<App>| {
        account_pick::add_as_drawn(&rt.state, crate::state::FIRST).map(|(account, _)| account)
    };
    let (account, older) =
        account_pick::add_as_drawn(&rt.state, crate::state::FIRST).expect("A is picked");
    assert_eq!(account, ACCOUNT_A);
    focus(&mut rt, &key);
    push(&mut rt, Key::Text(" ".into()));
    assert_eq!(picked(&rt).as_deref(), Some(API_KEY), "the pick moved");
    focus(&mut rt, &a);
    push(&mut rt, Key::Text(" ".into()));
    assert_eq!(picked(&rt).as_deref(), Some(ACCOUNT_A), "and came back");
    rt.update(move |s, tx| older(s, tx));
    settle(&mut rt, 2);
    assert!(sheet_open(&rt), "the older Add account left the sheet open");
    assert_eq!(plan(&rt), None, "the older Add account changed nothing");
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(plan(&rt), Some(set(GLOBAL, &[ACCOUNT_A])));
}

/// A provider's own accounts move with their buttons and with Alt and the
/// arrows, go with Remove, and "Use default order" takes the saved order
/// out. The order every provider follows is never touched.
#[test]
fn saved_accounts_move_go_and_follow_the_default_again() {
    let mut rt = open(
        json!({"accounts":{"order":["global-a"]},
               "providers":{"anthropic":{"accounts":{"order":["work", "personal", "backup"]}}}}),
        Some(routing()),
    );
    visit(&mut rt, ANTHROPIC);
    let pane = pane_id(&rt.state);
    click_on(&mut rt, &fields::move_key(pane, ANTHROPIC, 0, 1));
    assert_eq!(
        plan(&rt),
        Some(set(ANTHROPIC, &["personal", "work", "backup"]))
    );
    focus(&mut rt, &order::saved_key(pane, ANTHROPIC, 2));
    press(
        &mut rt,
        Key::Up,
        Mods {
            alt: true,
            ..Mods::default()
        },
    );
    assert_eq!(
        plan(&rt),
        Some(set(ANTHROPIC, &["personal", "backup", "work"]))
    );
    click_on(&mut rt, &order::remove_key(pane, ANTHROPIC, 0));
    assert_eq!(plan(&rt), Some(set(ANTHROPIC, &["backup", "work"])));
    assert!(!shows(&rt, "global-a"), "never the default order's rows");
    click_on(&mut rt, &order::default_key(pane, ANTHROPIC));
    assert_eq!(
        plan(&rt),
        Some(json!([{"layer":"user", "module_id":MODULE, "path":ANTHROPIC, "remove":true}]))
    );
}

/// A provider with no order of its own shows the default order's accounts
/// read-only, marked as the default's. Its first account starts a list of
/// its own, never a copy of the default, and "Use default order" over that
/// unsaved list leaves no change at all.
#[test]
fn a_provider_without_its_own_order_shows_the_default_read_only() {
    let mut rt = open(json!({"accounts":{"order":["global-a"]}}), Some(routing()));
    visit(&mut rt, ANTHROPIC);
    let pane = pane_id(&rt.state);
    wait_for(&mut rt, |rt| shows(rt, "Use default \u{b7} 1 account"));
    assert!(shows(&rt, "global-a"));
    assert!(rect_of(&rt, &order::remove_key(pane, ANTHROPIC, 0)).is_none());
    assert!(rect_of(&rt, &fields::move_key(pane, ANTHROPIC, 0, 1)).is_none());
    assert!(rect_of(&rt, &order::default_key(pane, ANTHROPIC)).is_none());
    answer(&mut rt, body("provider-filter.json"));
    open_sheet(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    click_on(&mut rt, &account_pick::row_key(API_KEY));
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(plan(&rt), Some(set(ANTHROPIC, &[API_KEY])));
    wait_for(&mut rt, |rt| {
        shows(rt, "1 account \u{b7} Overrides default")
    });
    click_on(&mut rt, &order::default_key(pane, ANTHROPIC));
    assert_eq!(plan(&rt), None);
}

/// A blank saved entry names no account: it reads Not listed whatever the
/// read, and it still moves and goes.
#[test]
fn a_blank_saved_entry_reads_not_listed_and_can_go() {
    let mut rt = open(json!({"accounts":{"order":["", "work"]}}), Some(routing()));
    visit(&mut rt, GLOBAL);
    let pane = pane_id(&rt.state);
    let first = order::saved_key(pane, GLOBAL, 0);
    wait_for(&mut rt, |rt| {
        label_of(rt, &first).as_deref() == Some("1. Not listed")
    });
    click_on(&mut rt, &order::remove_key(pane, GLOBAL, 0));
    assert_eq!(plan(&rt), Some(set(GLOBAL, &["work"])));
}

/// Where the module only declares routing, the order shows read-only with
/// its caption: no Add account…, no moves or Remove, no account read and
/// no account-selection copy.
#[test]
fn a_module_that_only_declares_routing_shows_the_order_read_only() {
    let mut rt = open(json!({"accounts":{"order":["work"]}}), Some(two_claim()));
    wait_for(&mut rt, |rt| shows(rt, "1 account"));
    assert!(!shows(&rt, order_words::STICKY));
    let page = Page::Values(MODULE.into(), GLOBAL.into());
    rt.update(|s, tx| go(s, pane_id(s), page, tx));
    let pane = pane_id(&rt.state);
    wait_for(&mut rt, |rt| shows(rt, order::HEADING) && shows(rt, "work"));
    assert!(rect_of(&rt, &value(&rt, GLOBAL)).is_none(), "no Add");
    assert!(rect_of(&rt, &order::remove_key(pane, GLOBAL, 0)).is_none());
    assert!(!shows(&rt, order_words::STICKY));
    assert!(account_calls(&rt).is_empty());
    assert_eq!(plan(&rt), None);
}

#[test]
fn fixed_order_without_the_routing_page_makes_no_promise_about_existing_chats() {
    for (direction, end) in [("main-first", "first"), ("fallback-first", "last")] {
        let user =
            json!({"accounts": {"strategy":"ordered", "ordered":direction,"order":["a","b"]}});
        let mut rt = open(user, Some(routing()));
        let line = format!("New chats use the {end} available account in this list.");
        assert!(rt.state.data.routing_page.draft().page().is_none());
        assert!(
            !shows(&rt, order_words::ORDERED) && !shows(&rt, order_words::ORDERED_BOTTOM_UP),
            "no Routing page has answered"
        );
        assert!(shows(&rt, &line));
        visit(&mut rt, GLOBAL);
        assert!(shows(&rt, &line));
        assert_eq!(plan(&rt), None);
    }
}

/// On the Routing page the order's row says what it holds in the order's
/// own caption and what the list does under the account selection that
/// applies; the direction setting says sticky selection pays it no heed.
/// Without a catalog the same row reads as any list's.
#[test]
fn the_order_row_says_what_it_holds_and_what_the_list_does() {
    let user = json!({"accounts":{"order":["a", "b"]}});
    let mut rt = open(user.clone(), Some(routing()));
    wait_for(&mut rt, |rt| {
        shows(rt, "2 accounts")
            && shows(rt, order_words::STICKY)
            && shows(rt, order_words::DIRECTION_IGNORED)
    });
    assert!(!shows(&rt, "listed by account ID"));

    let mut rt = open(user, None);
    wait_for(&mut rt, |rt| {
        shows(rt, "a, b") && shows(rt, "listed by account ID")
    });
    assert!(!shows(&rt, order_words::STICKY));
    assert!(!shows(&rt, order_words::DIRECTION_IGNORED));
}

/// How many drawn texts read exactly `words`.
fn exactly(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .count()
}

/// The order every provider follows says nothing over its card beyond the
/// card itself: no caption line, as its row on the page above has one.
#[test]
fn the_default_orders_page_has_no_caption_line() {
    let mut rt = open(json!({"accounts":{"order":["work"]}}), Some(routing()));
    visit(&mut rt, GLOBAL);
    wait_for(&mut rt, |rt| shows(rt, order::HEADING) && shows(rt, "work"));
    assert_eq!(exactly(&rt, "1 account"), 0);

    let mut rt = open(json!({"accounts":{"order":[]}}), Some(routing()));
    visit(&mut rt, GLOBAL);
    wait_for(&mut rt, |rt| shows(rt, order::EMPTY_ABOUT));
    assert_eq!(
        exactly(&rt, order_words::NO_PREFERENCE),
        1,
        "the card's alone"
    );
}

/// A provider that follows the default order says so over the default's
/// accounts, each marked as the default's, none of them movable.
#[test]
fn a_provider_that_follows_the_default_says_so_over_its_rows() {
    let mut rt = open(
        json!({"accounts":{"order":["global-a", "global-b"]}}),
        Some(routing()),
    );
    visit(&mut rt, ANTHROPIC);
    let pane = pane_id(&rt.state);
    wait_for(&mut rt, |rt| {
        exactly(rt, "Use default \u{b7} 2 accounts") == 1
            && shows(rt, "global-a")
            && shows(rt, "global-b")
    });
    assert_eq!(
        exactly(&rt, words::TAG_DEFAULT),
        2,
        "each row is the default's"
    );
    for at in 0..2 {
        assert!(rect_of(&rt, &order::remove_key(pane, ANTHROPIC, at)).is_none());
    }
    assert!(rect_of(&rt, &order::default_key(pane, ANTHROPIC)).is_none());
}

/// A provider with an order of its own says it overrides the default, and
/// its rows are its own: movable, removable, unmarked.
#[test]
fn a_provider_that_overrides_the_default_says_so_over_its_rows() {
    let mut rt = open(
        json!({"accounts":{"order":["global-a"]},
               "providers":{"anthropic":{"accounts":{"order":["work"]}}}}),
        Some(routing()),
    );
    visit(&mut rt, ANTHROPIC);
    let pane = pane_id(&rt.state);
    wait_for(&mut rt, |rt| {
        exactly(rt, "1 account \u{b7} Overrides default") == 1 && shows(rt, "work")
    });
    assert_eq!(exactly(&rt, words::TAG_DEFAULT), 0);
    assert!(!shows(&rt, "global-a"));
    assert!(rect_of(&rt, &order::remove_key(pane, ANTHROPIC, 0)).is_some());
    assert!(rect_of(&rt, &order::default_key(pane, ANTHROPIC)).is_some());
}

#[path = "account_order_press_tests.rs"]
mod presses;
#[path = "account_order_review_tests.rs"]
mod reviewed;
#[path = "account_order_window_tests.rs"]
mod windows;
