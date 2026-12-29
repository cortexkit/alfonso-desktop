//! Presses on a preferred account order on the Routing page, by keyboard
//! and by pointer, over the schema Routing serves now, which marks none of
//! its lists as ordered (`x-ck-ordered`). Each press that may change the
//! order changes it exactly as it says; every other press changes nothing.
//! A press drawn before the routing provider, the link to the daemon, the
//! read of Routing's accounts or the sheet changed acts on nothing, and a
//! press made afterwards follows what the page offers then.

use alfonso_core::panes::settings::editing::ListEdit;
use alfonso_core::wire::Link;
use subc_client_rs::ConnectionState;

use super::*;
use crate::panes::settings::account_pick::{Drawn, KeptPress};
// The Add sheet's check, named apart from this module's own `sheet_open`,
// which asks about the account sheet.
use crate::panes::settings::tests::edits::{
    sheet_open as add_sheet_open, sheet_ready, sheet_value,
};

const GATEWAY: &str = "gateway:anthropic-gw-example";

/// A key pressed with Alt held, as the order's rows move by.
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

/// What the order's controls at `path` act on as the page draws them now:
/// a press of any of them, kept to be made later.
fn drawn(rt: &Runtime<App>, path: &str) -> Drawn {
    Drawn::now(&rt.state, &everywhere(), path).expect("the order is on the page")
}

/// Makes `edit` in the first window with a press drawn as `drawn`; true
/// when the draft took it.
fn press_drawn(rt: &mut Runtime<App>, drawn: &Drawn, edit: ListEdit<'static>) -> bool {
    let mut took = false;
    rt.update(|s, tx| took = drawn.edit(s, tx.window_key(), edit));
    settle(rt, 2);
    took
}

/// Makes a press of Add account kept from an earlier sheet.
fn press_kept(rt: &mut Runtime<App>, kept: &KeptPress) {
    rt.update(|s, tx| kept(s, tx));
    settle(rt, 2);
}

/// Puts a blank item at the end of the order at `path` in the first
/// window's draft, still waiting for its value, and waits for its box. A
/// list's Add now opens the Add sheet, which stages only finished items,
/// so no press makes such an item any more; the order still refuses its
/// presses for any draft that holds one, which these tests keep in force.
fn unfinished_item(rt: &mut Runtime<App>, path: &str) {
    rt.update(|s, _| {
        let added =
            crate::panes::settings::change(s, crate::state::FIRST, &everywhere(), |forms| {
                (forms.list_edit(path, ListEdit::Add), true)
            });
        assert_eq!(added, Some(true), "the draft takes a blank item");
    });
    settle(rt, 3);
    let waiting = value(rt, &format!("{path}/1"));
    wait_for(rt, |rt| rect_of(rt, &waiting).is_some());
}

/// The account the first window's sheet holds picked.
fn picked(rt: &Runtime<App>) -> Option<String> {
    account_pick::add_as_drawn(&rt.state, crate::state::FIRST).map(|(account, _)| account)
}

/// Answers `call` with `reply`, whichever read is the latest.
fn answer_call(rt: &mut Runtime<App>, call: &Call, reply: Result<Vec<u8>, Failure>) {
    let call = call.clone();
    rt.update(move |s, _| match reply {
        Ok(bytes) => reads::answer(&mut s.data, &call, MODULE, Ok(&bytes)),
        Err(failure) => reads::answer(&mut s.data, &call, MODULE, Err(failure)),
    });
    settle(rt, 3);
}

/// Holds the pointer down on `key`, runs `change`, then lets go where it
/// was pressed.
fn held(rt: &mut Runtime<App>, key: &str, change: impl FnOnce(&mut Runtime<App>)) {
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
}

/// Opens the sheet, takes Routing's whole list as its read and picks the
/// account `id` by pointer; returns Add account's press as drawn then.
fn pick_from_fresh_sheet(rt: &mut Runtime<App>, id: &str) -> KeptPress {
    open_sheet(rt, GLOBAL);
    answer(rt, body("every-provider.json"));
    click_on(rt, &account_pick::row_key(id));
    let (account, press) =
        account_pick::add_as_drawn(&rt.state, crate::state::FIRST).expect("an account is picked");
    assert_eq!(account, id);
    press
}

/// The order every provider follows, whose schema marks no list as
/// ordered: its rows move by their own buttons and by Alt and the arrows,
/// go by Remove pressed or by Return on it, and take an account picked and
/// added by keyboard alone or by pointer. Each press changes the stored
/// order exactly as it says.
#[test]
fn the_default_order_changes_by_pointer_and_by_keyboard() {
    assert!(
        served()
            .raw
            .pointer("/properties/accounts/properties/order/x-ck-ordered")
            .is_none(),
        "the schema marks the order as no ordered list"
    );
    let mut rt = open(
        json!({"accounts":{"order":["work", "personal", "backup"]}}),
        Some(routing()),
    );
    visit(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    let pane = pane_id(&rt.state);
    click_on(&mut rt, &fields::move_key(pane, GLOBAL, 0, 1));
    assert_eq!(
        plan(&rt),
        Some(set(GLOBAL, &["personal", "work", "backup"]))
    );
    focus(&mut rt, &order::saved_key(pane, GLOBAL, 2));
    alt(&mut rt, Key::Up);
    assert_eq!(
        plan(&rt),
        Some(set(GLOBAL, &["personal", "backup", "work"]))
    );
    let moved = order::saved_key(pane, GLOBAL, 1);
    wait_for(&mut rt, |rt| focused(rt, &moved));
    alt(&mut rt, Key::Down);
    assert_eq!(
        plan(&rt),
        Some(set(GLOBAL, &["personal", "work", "backup"]))
    );
    enter(&mut rt, &order::remove_key(pane, GLOBAL, 0));
    assert_eq!(plan(&rt), Some(set(GLOBAL, &["work", "backup"])));

    // By keyboard alone: Return on Add account…, Down from the search to
    // the first account that can be picked, Return to pick it, then Tab to
    // the sheet's Add account and Return.
    let add = value(&rt, GLOBAL);
    let reads = account_calls(&rt).len();
    enter(&mut rt, &add);
    wait_for(&mut rt, |rt| {
        sheet_open(rt) && account_calls(rt).len() == reads + 1
    });
    answer(&mut rt, body("every-provider.json"));
    let a = account_pick::row_key(ACCOUNT_A);
    wait_for(&mut rt, |rt| {
        rect_of(rt, &a).is_some() && focused(rt, account_pick::SEARCH)
    });
    push(&mut rt, Key::Down);
    wait_for(&mut rt, |rt| focused(rt, &a));
    push(&mut rt, Key::Enter);
    assert!(sheet_open(&rt), "Return on an account only picks it");
    assert_eq!(picked(&rt).as_deref(), Some(ACCOUNT_A));
    assert_eq!(plan(&rt), Some(set(GLOBAL, &["work", "backup"])));
    tab_to(&mut rt, account_pick::ADD);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(plan(&rt), Some(set(GLOBAL, &["work", "backup", ACCOUNT_A])));
    wait_for(&mut rt, |rt| focused(rt, &add));

    // And by pointer.
    open_sheet(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    click_on(&mut rt, &account_pick::row_key(API_KEY));
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(
        plan(&rt),
        Some(set(GLOBAL, &["work", "backup", ACCOUNT_A, API_KEY]))
    );
}

/// A provider's own order moves by Alt and the arrows and by its rows'
/// buttons, takes an account added by keyboard, loses a row by pointer,
/// and goes back to the default order by Return on "Use default order".
/// The order every provider follows is never touched.
#[test]
fn a_providers_own_order_changes_by_pointer_and_by_keyboard() {
    let mut rt = open(
        json!({"accounts":{"order":["global-a"]},
               "providers":{"anthropic":{"accounts":{"order":["work", "personal", "backup"]}}}}),
        Some(routing()),
    );
    visit(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    let pane = pane_id(&rt.state);
    focus(&mut rt, &order::saved_key(pane, ANTHROPIC, 0));
    alt(&mut rt, Key::Down);
    assert_eq!(
        plan(&rt),
        Some(set(ANTHROPIC, &["personal", "work", "backup"]))
    );
    click_on(&mut rt, &fields::move_key(pane, ANTHROPIC, 2, -1));
    assert_eq!(
        plan(&rt),
        Some(set(ANTHROPIC, &["personal", "backup", "work"]))
    );

    let add = value(&rt, ANTHROPIC);
    enter(&mut rt, &add);
    wait_for(&mut rt, sheet_open);
    answer(&mut rt, body("provider-filter.json"));
    let a = account_pick::row_key(ACCOUNT_A);
    wait_for(&mut rt, |rt| {
        rect_of(rt, &a).is_some() && focused(rt, account_pick::SEARCH)
    });
    push(&mut rt, Key::Down);
    wait_for(&mut rt, |rt| focused(rt, &a));
    push(&mut rt, Key::Text(" ".into()));
    assert_eq!(picked(&rt).as_deref(), Some(ACCOUNT_A), "Space picks too");
    tab_to(&mut rt, account_pick::ADD);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(
        plan(&rt),
        Some(set(ANTHROPIC, &["personal", "backup", "work", ACCOUNT_A]))
    );

    click_on(&mut rt, &order::remove_key(pane, ANTHROPIC, 0));
    assert_eq!(
        plan(&rt),
        Some(set(ANTHROPIC, &["backup", "work", ACCOUNT_A]))
    );
    enter(&mut rt, &order::default_key(pane, ANTHROPIC));
    assert_eq!(
        plan(&rt),
        Some(json!([{"layer":"user", "module_id":MODULE, "path":ANTHROPIC, "remove":true}]))
    );
    wait_for(&mut rt, |rt| {
        exactly(rt, "Use default \u{b7} 1 account") == 1 && focused(rt, &add)
    });
}

/// Without the routing provider the same order is any list. The schema
/// marks it as no ordered list, so its items have no moves; the Routing
/// page's rows have their own.
#[test]
fn without_routing_the_order_has_no_moves_of_its_own() {
    let user = json!({"accounts":{"order":["work", "personal"]}});
    let mut rt = open(user.clone(), None);
    let page = Page::Values(MODULE.into(), GLOBAL.into());
    rt.update(|s, tx| go(s, pane_id(s), page, tx));
    let pane = pane_id(&rt.state);
    let first = value(&rt, "/accounts/order/0");
    wait_for(&mut rt, |rt| rect_of(rt, &first).is_some());
    assert!(rect_of(&rt, &order::remove_key(pane, GLOBAL, 0)).is_some());
    for (at, by) in [(0, 1), (1, -1)] {
        assert!(rect_of(&rt, &fields::move_key(pane, GLOBAL, at, by)).is_none());
    }
    assert!(!shows(&rt, account_pick::OPEN));
    assert!(account_calls(&rt).is_empty());

    let mut rt = open(user, Some(routing()));
    visit(&mut rt, GLOBAL);
    let pane = pane_id(&rt.state);
    for (at, by) in [(0, 1), (1, -1)] {
        let key = fields::move_key(pane, GLOBAL, at, by);
        wait_for(&mut rt, |rt| rect_of(rt, &key).is_some());
    }
}

/// The page of the order at `path`, which can't be read, offers nothing
/// that changes it, and nothing changes it: no Add account…, no typed
/// item, no moves or Remove. Opening the sheet, the rows' own presses made
/// now, a press on each drawn text holding `pressed` and the keys that
/// move a row all leave every draft as it was. `case` names what is
/// stored.
fn takes_no_press(rt: &mut Runtime<App>, path: &str, pressed: &str, case: &str) {
    let pane = pane_id(&rt.state);
    let before = rt.state.data.settings.drafts.clone();
    assert!(rect_of(rt, &value(rt, path)).is_none(), "{case}: no Add");
    assert!(!shows(rt, account_pick::OPEN), "{case}");
    for at in 0..2 {
        assert!(
            rect_of(rt, &order::remove_key(pane, path, at)).is_none(),
            "{case}: no Remove"
        );
        assert!(
            rect_of(rt, &order::saved_key(pane, path, at)).is_none(),
            "{case}: no row to move"
        );
        for by in [-1, 1] {
            assert!(rect_of(rt, &fields::move_key(pane, path, at, by)).is_none());
        }
    }
    assert!(rect_of(rt, &order::default_key(pane, path)).is_none());

    let opener = value(rt, path);
    rt.update(|s, tx| account_pick::open(s, &everywhere(), path, opener, tx));
    settle(rt, 2);
    assert!(!sheet_open(rt), "{case}: the sheet does not open");
    let now = drawn(rt, path);
    for edit in [
        ListEdit::Append(json!(ACCOUNT_A)),
        ListEdit::Remove(0),
        ListEdit::Move { from: 0, to: 1 },
    ] {
        assert!(!press_drawn(rt, &now, edit), "{case}");
    }
    let mut reset = true;
    rt.update(|s, tx| reset = now.reset(s, tx.window_key()));
    assert!(!reset, "{case}: no reset");

    let shown: Vec<[f32; 4]> = rt
        .elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(pressed)))
        .map(|e| e.rect)
        .collect();
    assert!(!shown.is_empty(), "{case}: {pressed} shows");
    for rect in shown {
        click(rt, rect);
        settle(rt, 2);
    }
    for _ in 0..6 {
        push(rt, Key::Tab);
        alt(rt, Key::Up);
        alt(rt, Key::Down);
    }
    assert_eq!(
        rt.state.data.settings.drafts, before,
        "{case}: nothing written"
    );
}

/// An order that is not a list, or holds something other than account
/// ids, is a value the setting doesn't take: the page reads Unavailable,
/// lists nothing and takes no press.
#[test]
fn an_order_that_is_not_a_list_of_ids_takes_no_press() {
    for stored in [json!("work"), json!(["work", 3])] {
        let mut rt = open(
            json!({"accounts":{"order": stored.clone()}}),
            Some(routing()),
        );
        visit(&mut rt, GLOBAL);
        answer(&mut rt, body("every-provider.json"));
        wait_for(&mut rt, |rt| shows(rt, words::TAG_UNREADABLE));
        let case = stored.to_string();
        takes_no_press(&mut rt, GLOBAL, words::TAG_UNREADABLE, &case);
        assert_eq!(plan(&rt), None);
    }
}

/// An item still waiting for its value in the order, made as any list's,
/// makes the order unreadable once the module provides routing: it reads
/// Unavailable and takes no press, and the waiting item stays as it was.
#[test]
fn an_order_with_an_item_still_typed_takes_no_press() {
    let mut rt = open(json!({"accounts":{"order":["work"]}}), None);
    let page = Page::Values(MODULE.into(), GLOBAL.into());
    rt.update(|s, tx| go(s, pane_id(s), page, tx));
    unfinished_item(&mut rt, GLOBAL);
    let typing = rt.state.data.settings.drafts.clone();
    assert!(
        typing.contains_key(&everywhere()),
        "the waiting item is the draft's"
    );
    rt.update(|s, _| s.data.apply_module_names(routing()));
    wait_for(&mut rt, |rt| {
        shows(rt, words::TAG_UNREADABLE) && shows(rt, "work")
    });
    takes_no_press(&mut rt, GLOBAL, "work", "a waiting item");
    assert_eq!(rt.state.data.settings.drafts, typing);
}

/// A provider with no order of its own, over a default order that can't
/// be read (one holding a number, or one with an item still typed), reads
/// "Use default · Unreadable" and refuses its first account. The default
/// is never repaired or copied.
#[test]
fn a_provider_over_an_unreadable_default_takes_no_press() {
    let mut rt = open(json!({"accounts":{"order":["work", 3]}}), Some(routing()));
    visit(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    wait_for(&mut rt, |rt| {
        exactly(rt, "Use default \u{b7} Unreadable") == 1 && shows(rt, "work")
    });
    takes_no_press(&mut rt, ANTHROPIC, "work", "a default holding a number");
    assert_eq!(plan(&rt), None);

    let mut rt = open(json!({"accounts":{"order":["work"]}}), None);
    let page = Page::Values(MODULE.into(), GLOBAL.into());
    rt.update(|s, tx| go(s, pane_id(s), page, tx));
    unfinished_item(&mut rt, GLOBAL);
    let typing = rt.state.data.settings.drafts.clone();
    rt.update(|s, _| s.data.apply_module_names(routing()));
    visit(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    wait_for(&mut rt, |rt| {
        exactly(rt, "Use default \u{b7} Unreadable") == 1 && shows(rt, "work")
    });
    takes_no_press(
        &mut rt,
        ANTHROPIC,
        "work",
        "a default with an item still typed",
    );
    assert_eq!(rt.state.data.settings.drafts, typing);
}

/// A provider's own order over the same unreadable default changes as
/// usual, and only the provider's own order.
#[test]
fn a_providers_own_order_over_an_unreadable_default_changes_as_usual() {
    let mut rt = open(
        json!({"accounts":{"order":["work", 3]},
               "providers":{"anthropic":{"accounts":{"order":["mine"]}}}}),
        Some(routing()),
    );
    visit(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    let pane = pane_id(&rt.state);
    wait_for(&mut rt, |rt| {
        exactly(rt, "1 account \u{b7} Overrides default") == 1
    });
    click_on(&mut rt, &order::remove_key(pane, ANTHROPIC, 0));
    assert_eq!(plan(&rt), Some(set(ANTHROPIC, &[])));
    open_sheet(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    click_on(&mut rt, &account_pick::row_key(ACCOUNT_A));
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(plan(&rt), Some(set(ANTHROPIC, &[ACCOUNT_A])));
}

/// Losing the routing provider retires every press drawn before it: a
/// pointer held on Remove while the provider goes, and Remove, a move or
/// an account kept from before, change nothing. Where the module now only
/// declares routing, the order is read-only and a fresh press finds
/// nothing to change. Where it doesn't route at all, the order is any list
/// again, and a fresh press changes it as any list's does.
#[test]
fn losing_the_routing_provider_retires_the_presses_drawn_before() {
    let user = json!({"accounts":{"order":["work", "personal"]}});
    let edits = || {
        [
            ListEdit::Remove(0),
            ListEdit::Move { from: 0, to: 1 },
            ListEdit::Append(json!(ACCOUNT_A)),
        ]
    };

    // To a module that only declares routing, as when two claim it.
    let mut rt = open(user.clone(), Some(routing()));
    visit(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    let pane = pane_id(&rt.state);
    let remove = order::remove_key(pane, GLOBAL, 0);
    // A press kept this way acts while nothing changed under it.
    let moved = drawn(&rt, GLOBAL);
    assert!(press_drawn(
        &mut rt,
        &moved,
        ListEdit::Move { from: 0, to: 1 }
    ));
    let before = Some(set(GLOBAL, &["personal", "work"]));
    assert_eq!(plan(&rt), before);
    let kept = drawn(&rt, GLOBAL);
    held(&mut rt, &remove, |rt| {
        rt.update(|s, _| s.data.apply_module_names(two_claim()));
        settle(rt, 2);
    });
    assert_eq!(plan(&rt), before, "a Remove held while the provider went");
    for edit in edits() {
        assert!(!press_drawn(&mut rt, &kept, edit));
    }
    wait_for(&mut rt, |rt| {
        shows(rt, "work") && rect_of(rt, &order::remove_key(pane, GLOBAL, 0)).is_none()
    });
    assert!(rect_of(&rt, &value(&rt, GLOBAL)).is_none(), "no Add");
    let fresh = drawn(&rt, GLOBAL);
    for edit in edits() {
        assert!(!press_drawn(&mut rt, &fresh, edit), "read-only now");
    }
    let opener = value(&rt, GLOBAL);
    rt.update(|s, tx| account_pick::open(s, &everywhere(), GLOBAL, opener, tx));
    settle(&mut rt, 2);
    assert!(!sheet_open(&rt));
    assert_eq!(plan(&rt), before);

    // To a module that doesn't route.
    let mut rt = open(user, Some(routing()));
    visit(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    let pane = pane_id(&rt.state);
    let remove = order::remove_key(pane, GLOBAL, 0);
    let kept = drawn(&rt, GLOBAL);
    held(&mut rt, &remove, |rt| {
        rt.update(|s, _| s.data.apply_module_names(catalog_of(&[(MODULE, false)])));
        settle(rt, 2);
    });
    assert_eq!(plan(&rt), None, "a Remove held while routing went");
    for edit in edits() {
        assert!(!press_drawn(&mut rt, &kept, edit));
    }
    let first = value(&rt, "/accounts/order/0");
    wait_for(&mut rt, |rt| rect_of(rt, &first).is_some());
    click_on(&mut rt, &remove);
    assert_eq!(plan(&rt), Some(set(GLOBAL, &["personal"])));
    let add = value(&rt, GLOBAL);
    enter(&mut rt, &add);
    // Without routing the order's Add is any list's: it opens the Add
    // sheet, and the item goes into the order when the sheet's Add is
    // pressed.
    let typed = sheet_value(&mut rt, 0);
    wait_for(&mut rt, |rt| focused(rt, &typed));
    push(&mut rt, Key::Text("backup".into()));
    wait_for(&mut rt, sheet_ready);
    push(&mut rt, Key::Enter);
    assert!(!add_sheet_open(&rt), "Add closes the sheet");
    assert_eq!(plan(&rt), Some(set(GLOBAL, &["personal", "backup"])));
}

/// A refresh that is late and then fails adds nothing at any point: while
/// it is out the sheet lists no account and its Add account does nothing;
/// once it fails the sheet says so with Try again. Only an account picked
/// from the read Try again brings is added.
#[test]
fn a_late_refresh_that_fails_adds_nothing_before_a_fresh_pick() {
    let mut rt = open(json!({"accounts":{"order":["work"]}}), Some(routing()));
    visit(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    open_sheet(&mut rt, GLOBAL);
    let late = account_calls(&rt).pop().unwrap();
    let a = account_pick::row_key(ACCOUNT_A);
    for _ in 0..3 {
        settle(&mut rt, 2);
        assert!(shows(&rt, account_pick::LOADING));
        assert!(
            rect_of(&rt, &a).is_none(),
            "no account while the read is out"
        );
    }
    assert_eq!(picked(&rt), None);
    click_on(&mut rt, account_pick::ADD);
    push(&mut rt, Key::Enter);
    assert!(sheet_open(&rt));
    assert_eq!(plan(&rt), None, "nothing while the read is out");

    answer_call(&mut rt, &late, refusal("not-ready.json"));
    wait_for(&mut rt, |rt| {
        shows(rt, account_pick::FAILED) && rect_of(rt, account_pick::RETRY).is_some()
    });
    click_on(&mut rt, account_pick::ADD);
    assert!(sheet_open(&rt));
    assert_eq!(plan(&rt), None, "nothing once it failed");

    let reads = account_calls(&rt).len();
    enter(&mut rt, account_pick::RETRY);
    wait_for(&mut rt, |rt| account_calls(rt).len() == reads + 1);
    assert!(shows(&rt, account_pick::LOADING));
    click_on(&mut rt, account_pick::ADD);
    assert_eq!(plan(&rt), None, "nothing while Try again's read is out");
    answer(&mut rt, body("every-provider.json"));
    wait_for(&mut rt, |rt| rect_of(rt, &a).is_some());
    click_on(&mut rt, account_pick::ADD);
    assert!(sheet_open(&rt));
    assert_eq!(plan(&rt), None, "nothing picked yet");
    click_on(&mut rt, &a);
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(plan(&rt), Some(set(GLOBAL, &["work", ACCOUNT_A])));
}

/// Pick an account, then search until it is hidden while another shows:
/// Return and a press on Add account add nothing, the account still shown
/// is not picked in its place, and Add account kept from before the search
/// adds nothing either. The account shown, once picked, is the one added.
#[test]
fn a_pick_the_search_hides_is_not_replaced() {
    let mut rt = open(json!({"accounts":{"order":[]}}), Some(routing()));
    visit(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    let older = pick_from_fresh_sheet(&mut rt, ACCOUNT_A);
    let [a, gateway] = [ACCOUNT_A, GATEWAY].map(account_pick::row_key);
    focus(&mut rt, account_pick::SEARCH);
    push(&mut rt, Key::Text("gateway".into()));
    wait_for(&mut rt, |rt| {
        rect_of(rt, &a).is_none() && rect_of(rt, &gateway).is_some()
    });
    assert_eq!(
        picked(&rt),
        None,
        "the hidden pick is gone, none in its place"
    );
    push(&mut rt, Key::Enter);
    click_on(&mut rt, account_pick::ADD);
    press_kept(&mut rt, &older);
    assert!(sheet_open(&rt));
    assert_eq!(plan(&rt), None);
    assert_eq!(picked(&rt), None);

    focus(&mut rt, &gateway);
    push(&mut rt, Key::Enter);
    assert_eq!(picked(&rt).as_deref(), Some(GATEWAY));
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(plan(&rt), Some(set(GLOBAL, &[GATEWAY])));
}

/// Leave the order and come back to the same page: the new visit reads
/// again. Answers to the earlier visit's read, a success, an error and an
/// empty success, come in while the new read is out and after an account
/// was picked from it: none ends the new read's wait, replaces what it
/// listed or clears the pick.
#[test]
fn answers_to_an_earlier_visit_change_nothing() {
    let mut rt = open(json!({"accounts":{"order":[]}}), Some(routing()));
    visit(&mut rt, GLOBAL);
    let old = account_calls(&rt).pop().unwrap();
    rt.update(|s, tx| go(s, pane_id(s), Page::Module(MODULE.into()), tx));
    settle(&mut rt, 3);
    visit(&mut rt, GLOBAL);
    let new = account_calls(&rt).pop().unwrap();
    assert_eq!(
        (&new.page, &new.window),
        (&old.page, &old.window),
        "the same page"
    );
    assert!(new.visit > old.visit && new.stamp.request > old.stamp.request);
    let reads = account_calls(&rt).len();
    let add = value(&rt, GLOBAL);
    enter(&mut rt, &add);
    wait_for(&mut rt, sheet_open);
    assert_eq!(account_calls(&rt).len(), reads, "the new read is still out");
    answer_call(&mut rt, &old, body("every-provider.json"));
    answer_call(&mut rt, &old, refusal("not-ready.json"));
    assert!(
        shows(&rt, account_pick::LOADING),
        "still waiting for the new read"
    );
    assert!(!shows(&rt, account_pick::FAILED));

    answer_call(&mut rt, &new, body("every-provider.json"));
    let a = account_pick::row_key(ACCOUNT_A);
    click_on(&mut rt, &a);
    assert_eq!(picked(&rt).as_deref(), Some(ACCOUNT_A));
    answer_call(&mut rt, &old, body("unknown-provider.json"));
    answer_call(&mut rt, &old, refusal("not-ready.json"));
    answer_call(&mut rt, &old, body("provider-filter.json"));
    assert_eq!(picked(&rt).as_deref(), Some(ACCOUNT_A), "the pick holds");
    assert!(rect_of(&rt, &account_pick::row_key(GATEWAY)).is_some());
    assert!(!shows(&rt, account_pick::NONE_TO_ADD) && !shows(&rt, account_pick::FAILED));
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(plan(&rt), Some(set(GLOBAL, &[ACCOUNT_A])));
}

/// Add account kept from a sheet adds nothing once that sheet was closed,
/// even in a sheet opened again with the same account picked; nor while
/// another dialog covers the sheet, nor once another dialog took its
/// place. The sheet open on top adds as usual.
#[test]
fn a_closed_covered_or_replaced_sheet_keeps_no_press() {
    let mut rt = open(json!({"accounts":{"order":[]}}), Some(routing()));
    visit(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    let closed = pick_from_fresh_sheet(&mut rt, ACCOUNT_A);
    click_on(&mut rt, account_pick::CANCEL);
    crate::dialog::discard::let_go(&mut rt);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    press_kept(&mut rt, &closed);
    assert_eq!(plan(&rt), None, "a press from the closed sheet");

    let covered = pick_from_fresh_sheet(&mut rt, ACCOUNT_A);
    press_kept(&mut rt, &closed);
    assert!(sheet_open(&rt));
    assert_eq!(plan(&rt), None, "a press from the earlier sheet");
    let add = rect_of(&rt, account_pick::ADD).unwrap();
    let other = || Dialog::SettingsProtection("settings-protection".into());
    rt.update(|s, _| s.cover_with_reader(crate::state::FIRST, other(), None));
    settle(&mut rt, 3);
    assert!(!sheet_open(&rt), "the sheet is under another dialog");
    press_kept(&mut rt, &covered);
    assert_eq!(plan(&rt), None, "Add account under another dialog");
    click(&mut rt, add);
    settle(&mut rt, 2);
    assert_eq!(plan(&rt), None, "a press where Add account was");
    // That press may have closed the other dialog; either way the sheet
    // comes back on top.
    rt.update(|s, _| {
        if matches!(
            s.windows.first().dialog.as_ref(),
            Some(Dialog::SettingsProtection(_))
        ) {
            s.close_dialog(crate::state::FIRST);
        }
    });
    wait_for(&mut rt, sheet_open);

    rt.update(|s, _| s.open_dialog(crate::state::FIRST, other()));
    settle(&mut rt, 3);
    assert!(!sheet_open(&rt));
    press_kept(&mut rt, &covered);
    assert_eq!(plan(&rt), None, "a press from the sheet replaced");
    rt.update(|s, _| s.close_dialog(crate::state::FIRST));
    settle(&mut rt, 3);

    // Add account as drawn by the sheet on top adds.
    let on_top = pick_from_fresh_sheet(&mut rt, ACCOUNT_A);
    press_kept(&mut rt, &on_top);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(plan(&rt), Some(set(GLOBAL, &[ACCOUNT_A])));
}

/// The link to the daemon drops while an account is picked: Add account
/// kept from before adds nothing, then or once the link is back. Only an
/// account picked from a read over the new link is added.
#[test]
fn a_dropped_link_retires_the_sheets_presses() {
    let mut rt = open(json!({"accounts":{"order":[]}}), Some(routing()));
    visit(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    let older = pick_from_fresh_sheet(&mut rt, ACCOUNT_A);
    rt.update(|s, _| {
        crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped);
        *s.data.link = Link::Unavailable("The daemon stopped.".into());
    });
    settle(&mut rt, 3);
    press_kept(&mut rt, &older);
    assert_eq!(plan(&rt), None, "while the link is down");
    assert_eq!(picked(&rt), None);

    let reads = account_calls(&rt).len();
    rt.update(|s, _| {
        crate::source::connection::connection_changed(
            &mut s.data,
            ConnectionState::Restored { epoch: 2 },
        );
        linked(s);
        s.data.apply_module_names(routing());
    });
    wait_for(&mut rt, |rt| account_calls(rt).len() > reads);
    press_kept(&mut rt, &older);
    assert_eq!(plan(&rt), None, "once the link is back");
    assert!(sheet_open(&rt), "the sheet stays open across the drop");
    answer(&mut rt, body("every-provider.json"));
    let a = account_pick::row_key(ACCOUNT_A);
    wait_for(&mut rt, |rt| rect_of(rt, &a).is_some());
    press_kept(&mut rt, &older);
    assert_eq!(plan(&rt), None, "a pick from before the link dropped");
    assert_eq!(picked(&rt), None);
    click_on(&mut rt, &a);
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(plan(&rt), Some(set(GLOBAL, &[ACCOUNT_A])));
}

/// Checks that the row presses `kept` was drawn for (Remove, a move and
/// "Use default order") change nothing now; `why` names what changed since.
fn rows_refuse(rt: &mut Runtime<App>, kept: &Drawn, why: &str) {
    let before = plan(rt);
    for edit in [ListEdit::Remove(0), ListEdit::Move { from: 0, to: 1 }] {
        assert!(!press_drawn(rt, kept, edit), "{why}");
    }
    let mut reset = true;
    rt.update(|s, tx| reset = kept.reset(s, tx.window_key()));
    settle(rt, 2);
    assert!(!reset, "{why}: Use default order");
    assert_eq!(plan(rt), before, "{why}: nothing written");
}

/// A row's Remove, its moves and "Use default order", kept from before the
/// connection changed, change nothing once it has, though the order and
/// the draft read as they did; the same presses drawn afterwards act.
/// First across a link that drops and comes back, then across a change of
/// the connection alone, with the module catalog as it was.
#[test]
fn a_changed_connection_retires_the_rows_presses() {
    let user = json!({"providers":{"anthropic":{"accounts":{"order":["work", "personal"]}}}});
    let mut rt = open(user.clone(), Some(routing()));
    visit(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    let kept = drawn(&rt, ANTHROPIC);
    rt.update(|s, _| {
        crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped);
        *s.data.link = Link::Unavailable("The daemon stopped.".into());
    });
    settle(&mut rt, 3);
    let reads = account_calls(&rt).len();
    rt.update(|s, _| {
        crate::source::connection::connection_changed(
            &mut s.data,
            ConnectionState::Restored { epoch: 2 },
        );
        linked(s);
        s.data.apply_module_names(routing());
    });
    wait_for(&mut rt, |rt| account_calls(rt).len() > reads);
    answer(&mut rt, body("provider-filter.json"));
    assert_eq!(
        drawn(&rt, ANTHROPIC).view,
        kept.view,
        "the order reads as before"
    );
    assert_eq!(plan(&rt), None);
    rows_refuse(&mut rt, &kept, "across a dropped link");
    let fresh = drawn(&rt, ANTHROPIC);
    assert!(press_drawn(
        &mut rt,
        &fresh,
        ListEdit::Move { from: 0, to: 1 }
    ));
    assert_eq!(plan(&rt), Some(set(ANTHROPIC, &["personal", "work"])));

    // The real case this stands for: the module catalog's opening list
    // brings the connection's epoch while the app held none, and the
    // catalog it applies is equal to the one held
    // (`Data::restored_catalog`). Only the connection changes; the
    // catalog, the order and the draft read as they did.
    let mut rt = open(user, Some(routing()));
    visit(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    assert_eq!(
        rt.state.data.sign_ins_transport_epoch, None,
        "no epoch held"
    );
    let kept = drawn(&rt, ANTHROPIC);
    let names = crate::shown::Shown::version(&rt.state.data.module_names);
    let drafts = rt.state.data.settings.drafts.clone();
    rt.update(|s, _| {
        s.data.sign_ins_transport_epoch = Some(1);
        s.data.apply_module_names(routing());
    });
    settle(&mut rt, 3);
    // Routing's accounts are read again over the new connection, so the
    // rows are named as before too.
    let reads = account_calls(&rt).len();
    rt.update(|s, _| {
        use crate::source::settings_reads::Driver;
        let owner = Driver::owner(s, crate::state::FIRST);
        if Driver::read_accounts_again(&mut s.data, owner, &everywhere(), ANTHROPIC) {
            s.wake_for_poll();
        }
    });
    wait_for(&mut rt, |rt| account_calls(rt).len() > reads);
    answer(&mut rt, body("provider-filter.json"));
    assert_eq!(
        crate::shown::Shown::version(&rt.state.data.module_names),
        names,
        "the catalog is as it was"
    );
    assert_eq!(
        drawn(&rt, ANTHROPIC).view,
        kept.view,
        "the order reads as before"
    );
    assert_eq!(
        rt.state.data.settings.drafts, drafts,
        "the draft reads as before"
    );
    rows_refuse(&mut rt, &kept, "across a change of the connection alone");
    let fresh = drawn(&rt, ANTHROPIC);
    let mut reset = false;
    rt.update(|s, tx| reset = fresh.reset(s, tx.window_key()));
    settle(&mut rt, 2);
    assert!(reset, "Use default order drawn now");
    assert_eq!(
        plan(&rt),
        Some(json!([{"layer":"user", "module_id":MODULE, "path":ANTHROPIC, "remove":true}]))
    );
}
