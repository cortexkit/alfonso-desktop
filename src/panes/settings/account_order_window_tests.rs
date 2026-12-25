//! Two windows on preferred account orders of the same draft. Each window
//! keeps its own read of Routing's accounts, its own sheet with its search
//! and pick, and its own presses. A change one window makes shows at once
//! in every view of the same draft, where it retires the presses drawn
//! before it; a provider that follows the default order shows a change to
//! that order; another draft is left as it was.

use super::*;

/// The second window's key.
const B: &str = "b";
const WORKSPACE: &str = "acct-openai-workspace";

/// Whether window `which` shows the sheet that adds an account.
fn sheet_in(rt: &Runtime<App>, which: Option<&str>) -> bool {
    matches!(
        rt.state.windows.get(which).dialog.as_ref(),
        Some(Dialog::AccountPick(_))
    )
}

/// Runs `act` with window B drawn and taking presses, then draws the first
/// window again.
fn in_b<R>(rt: &mut Runtime<App>, act: impl FnOnce(&mut Runtime<App>) -> R) -> R {
    rt.set_window_key(Some(B));
    settle(rt, 3);
    let out = act(rt);
    rt.set_window_key(None);
    settle(rt, 3);
    out
}

/// Opens window B beside the first, its gate settled, on the page of the
/// order at `path`, and draws it until its own read of Routing's accounts
/// is out; returns B's Settings pane.
fn open_b(rt: &mut Runtime<App>, path: &str) -> u64 {
    let before = account_calls(rt).len();
    rt.update(|s, _| {
        s.open_test_window(B);
        let now = crate::gate::now(s);
        *s.windows.get_mut(Some(B)).gate = Gate::settled(now);
    });
    let page = Page::Values(MODULE.into(), path.into());
    in_b(rt, |rt| {
        rt.update(|s, tx| {
            let pane = settings_pane(s, Some(B)).expect("B shows Settings");
            go(s, pane, page, tx);
        });
        wait_for(rt, |rt| account_calls(rt).len() > before);
    });
    settings_pane(&rt.state, Some(B)).unwrap()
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

/// Two windows on the order every provider follows each read for
/// themselves and keep their own sheet: B's search and pick never reach
/// the first window's sheet, and B's Add account pressed in the first
/// window does nothing. Once the first window adds an account, B's rows
/// show it at once, the presses B and the first window drew before it add
/// nothing in B, and B's own pick then adds as usual.
#[test]
fn two_windows_on_one_order_keep_their_own_sheets_and_presses() {
    let mut rt = open(json!({"accounts":{"order":["work"]}}), Some(routing()));
    visit(&mut rt, GLOBAL);
    let first = account_calls(&rt).pop().unwrap();
    answer_call(&mut rt, &first, body("every-provider.json"));
    let b_pane = open_b(&mut rt, GLOBAL);
    let second = account_calls(&rt).pop().unwrap();
    assert_ne!(second.window, first.window, "B reads for itself");
    assert_eq!(second.page, first.page);
    answer_call(&mut rt, &second, body("every-provider.json"));
    let [a, workspace] = [ACCOUNT_A, WORKSPACE].map(account_pick::row_key);

    let (b_pick, b_add) = in_b(&mut rt, |rt| {
        let reads = account_calls(rt).len();
        enter(rt, &fields::control_key(b_pane, GLOBAL));
        wait_for(rt, |rt| {
            sheet_in(rt, Some(B)) && account_calls(rt).len() == reads + 1
        });
        answer(rt, body("every-provider.json"));
        focus(rt, account_pick::SEARCH);
        push(rt, Key::Text("openai".into()));
        wait_for(rt, |rt| {
            rect_of(rt, &workspace).is_some() && rect_of(rt, &a).is_none()
        });
        click_on(rt, &workspace);
        account_pick::add_as_drawn(&rt.state, Some(B)).expect("B picked an account")
    });
    assert_eq!(b_pick, WORKSPACE);
    assert!(!sheet_open(&rt), "B's sheet is B's");

    open_sheet(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    wait_for(&mut rt, |rt| {
        rect_of(rt, &a).is_some() && rect_of(rt, &workspace).is_some()
    });
    assert!(
        account_pick::add_as_drawn(&rt.state, crate::state::FIRST).is_none(),
        "nothing picked here: B's search and pick are B's"
    );
    rt.update(|s, tx| b_add(s, tx));
    settle(&mut rt, 2);
    assert!(sheet_open(&rt));
    assert_eq!(plan(&rt), None, "B's Add account does nothing here");
    click_on(&mut rt, &a);
    let (_, first_add) =
        account_pick::add_as_drawn(&rt.state, crate::state::FIRST).expect("A is picked");
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    let added = set(GLOBAL, &["work", ACCOUNT_A]);
    assert_eq!(plan(&rt), Some(added.clone()));

    in_b(&mut rt, |rt| {
        let row = order::saved_key(b_pane, GLOBAL, 1);
        wait_for(rt, |rt| {
            label_of(rt, &row).is_some_and(|label| label.starts_with("2. "))
        });
        assert!(sheet_in(rt, Some(B)), "B's sheet stays open");
        rt.update(|s, tx| b_add(s, tx));
        settle(rt, 2);
        assert_eq!(
            plan(rt),
            Some(added.clone()),
            "B's press drawn before the first window's add"
        );
        rt.update(|s, tx| first_add(s, tx));
        settle(rt, 2);
        assert_eq!(plan(rt), Some(added.clone()), "the first window's press");
        assert!(sheet_in(rt, Some(B)));
        click_on(rt, account_pick::ADD);
        wait_for(rt, |rt| !sheet_in(rt, Some(B)));
        assert_eq!(plan(rt), Some(set(GLOBAL, &["work", ACCOUNT_A, WORKSPACE])));
    });
}

/// B shows a provider that follows the default order. An account the
/// first window adds to the default order shows in B at once, among the
/// default's rows, with no edit of the provider's own; a draft of another
/// module stays as it was.
#[test]
fn a_provider_shown_in_another_window_follows_a_change_to_the_default_order() {
    let mut rt = open(json!({"accounts":{"order":["work"]}}), Some(routing()));
    let other = DraftKey::new(sample::FLEXIBLE, Level::User);
    rt.update(|s, _| {
        let staged = s
            .data
            .settings
            .draft_forms(&other)
            .expect("the other module's settings are read")
            .stage("/max_runs", EditAction::Set(json!(6)));
        assert!(staged, "the other draft holds its change");
    });
    let held = rt.state.data.settings.drafts.get(&other).cloned();
    assert!(held.is_some());
    visit(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    let b_pane = open_b(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    in_b(&mut rt, |rt| {
        wait_for(rt, |rt| {
            exactly(rt, "Use default \u{b7} 1 account") == 1 && shows(rt, "work")
        });
    });

    open_sheet(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    click_on(&mut rt, &account_pick::row_key(ACCOUNT_A));
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    assert_eq!(plan(&rt), Some(set(GLOBAL, &["work", ACCOUNT_A])));

    in_b(&mut rt, |rt| {
        wait_for(rt, |rt| exactly(rt, "Use default \u{b7} 2 accounts") == 1);
        assert_eq!(exactly(rt, words::TAG_DEFAULT), 2, "both are the default's");
        for at in 0..2 {
            assert!(rect_of(rt, &order::remove_key(b_pane, ANTHROPIC, at)).is_none());
        }
    });
    assert_eq!(
        plan(&rt),
        Some(set(GLOBAL, &["work", ACCOUNT_A])),
        "no edit of the provider's own order"
    );
    assert_eq!(rt.state.data.settings.drafts.get(&other).cloned(), held);
}
