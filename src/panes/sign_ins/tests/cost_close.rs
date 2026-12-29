use alfonso_core::sign_ins::{cost::BalanceState, rows::RowAction, uses::Listing};
use rune::Tx;
use serde_json::json;

use super::super::{TITLE, actions, route};
use super::cost_transport::{KEY, STATUS, allowance, bytes, list, listed_key, transport, windows};
use crate::{screen_tests::window_draws::in_window, shown::Shown, state::App, views::place_key};

fn expand(s: &mut App, tx: &mut Tx) -> Listing {
    list(s, vec![listed_key()]);
    route::poll(s, tx);
    let state = &mut *s.panes.sign_ins;
    state.search.text = "OpenAI".into();
    assert!(state.vault.open_row(KEY));
    let listing = actions::opened(state).unwrap();
    state.picked = Some(listing.clone());
    state.opened_in = Some(listing.clone());
    state.picked_row = Some("not-yet-listed".into());
    route::poll(s, tx);
    listing
}

fn answer_status(s: &mut App, tx: &mut Tx) {
    let request = transport(s).take_request("spend.limits.status", json!({}));
    assert!(request.answer(Ok(STATUS.to_vec())));
    route::poll(s, tx);
}

fn complete(s: &mut App, tx: &mut Tx) -> Listing {
    let listing = expand(s, tx);
    answer_status(s, tx);
    let request = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
    assert!(request.answer(Ok(bytes(allowance()))));
    route::poll(s, tx);
    assert_active(s);
    listing
}

fn assert_active(s: &App) {
    assert_eq!(
        Shown::peek(&s.panes.sign_ins).cost.balance(),
        &BalanceState::Active {
            used: "0.650000001".into(),
            left: "0.599999999".into(),
            computers_missing: vec!["00000000000000000000000000000002".into()],
        }
    );
}

fn assert_listing(s: &App, listing: &Listing) {
    assert!(
        route::is_open(s),
        "the surviving window lost its passive route"
    );
    let state = Shown::peek(&s.panes.sign_ins);
    assert_eq!(state.vault.opened_row(), Some(KEY));
    assert_eq!(state.opened_in.as_ref(), Some(listing));
    assert_eq!(state.picked.as_ref(), Some(listing));
    assert_eq!(state.picked_row.as_deref(), Some("not-yet-listed"));
    assert_eq!(state.search.text, "OpenAI");
}

fn list_sequence(s: &App) -> u64 {
    Shown::peek(&s.panes.sign_ins).vault.highest_list_sequence()
}

#[test]
fn closing_one_listing_window_keeps_the_balance_and_wake_for_the_other() {
    let (mut rt, b) = windows();
    let mut listing = None;
    in_window(&mut rt, &b, |s, tx| listing = Some(complete(s, tx)));
    let sequence = list_sequence(&rt.state);
    let deadline = transport(&mut rt.state).wakes.last().unwrap().deadline;
    let wakes = transport(&mut rt.state).wakes.len();

    assert!(rt.request_close_window(&b));
    assert!(!rt.state.windows.has(Some(b.as_str())));
    assert_listing(&rt.state, &listing.unwrap());
    assert_active(&rt.state);
    rt.update(|s, tx| {
        route::poll(s, tx);
        assert_eq!(list_sequence(s), sequence);
        let transport = transport(s);
        assert!(transport.requests.is_empty());
        assert_eq!(transport.wakes.len(), wakes);
        assert_eq!(transport.wakes.last().unwrap().deadline, deadline);
    });
    rt.update(|s, tx| {
        s.gate_clock += 30.;
        assert!(transport(s).wakes.last_mut().unwrap().fire());
        assert!(
            transport(s).requests.is_empty(),
            "the wake only requests a poll"
        );
        route::poll(s, tx);
        transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        assert_active(s);

        s.press_view(place_key("Fleet"), tx);
        assert!(!route::is_open(s));
        assert!(s.panes.sign_ins.vault.opened_row().is_none());
        assert_eq!(s.panes.sign_ins.cost.balance(), &BalanceState::Pending);
        assert!(transport(s).wakes.len() > wakes);
        assert!(!transport(s).wakes.last_mut().unwrap().fire());
    });
}

#[test]
fn navigating_one_listing_window_and_closing_it_on_another_page_keeps_the_listing() {
    let (mut rt, b) = windows();
    let mut listing = None;
    in_window(&mut rt, &b, |s, tx| {
        let opened = complete(s, tx);
        s.press_view(place_key("Fleet"), tx);
        assert_ne!(s.view_of(tx.window_key()).template_name(), TITLE);
        assert_listing(s, &opened);
        assert_active(s);
        listing = Some(opened);
    });
    let sequence = list_sequence(&rt.state);
    let version = Shown::version(&rt.state.panes.sign_ins);
    let wakes = transport(&mut rt.state).wakes.len();
    assert!(rt.request_close_window(&b));
    assert_listing(&rt.state, &listing.unwrap());
    assert_active(&rt.state);
    assert_eq!(Shown::version(&rt.state.panes.sign_ins), version);
    assert_eq!(list_sequence(&rt.state), sequence);
    assert!(transport(&mut rt.state).requests.is_empty());
    assert_eq!(transport(&mut rt.state).wakes.len(), wakes);
    assert!(transport(&mut rt.state).wakes.last_mut().unwrap().fire());
}

#[test]
fn a_readied_removal_is_not_transferred_to_the_surviving_window() {
    let (mut rt, b) = windows();
    in_window(&mut rt, &b, |s, tx| {
        let listing = complete(s, tx);
        let row = s.panes.sign_ins.vault.row_key(KEY).unwrap();
        actions::action(s, 1, &listing, &row, &RowAction::Remove, "remove", tx);
        assert!(s.panes.sign_ins.remove.is_some());
    });
    assert!(rt.request_close_window(&b));
    let s = &mut rt.state;
    assert!(!route::is_open(s));
    assert!(s.panes.sign_ins.remove.is_none());
    assert!(s.panes.sign_ins.picked.is_none());
    assert!(s.panes.sign_ins.vault.opened_row().is_none());
    assert_eq!(s.panes.sign_ins.cost.balance(), &BalanceState::Pending);
    assert!(!transport(s).wakes.last_mut().unwrap().fire());
    assert!(transport(s).requests.is_empty());
}

#[test]
fn a_look_only_survivor_keeps_the_listing_but_not_its_balance_demand() {
    let (mut rt, b) = windows();
    let mut listing = None;
    let mut late = None;
    rt.update(|s, tx| {
        s.windows.get_mut(tx.window_key()).gate.look_only();
        // The regular window supplies demand even when the look-only
        // window runs every poll that completes the balance.
        listing = Some(complete(s, tx));
        s.gate_clock += 30.;
        route::poll(s, tx);
        late = Some(transport(s).take_request("allowance.left", json!({"credentials": [KEY]})));
        assert_active(s);
    });
    let listing = listing.unwrap();
    let sequence = list_sequence(&rt.state);

    in_window(&mut rt, &b, |s, tx| {
        s.press_view(place_key("Fleet"), tx);
        assert_listing(s, &listing);
        assert_eq!(s.panes.sign_ins.cost.balance(), &BalanceState::Pending);
        assert!(!transport(s).wakes.last_mut().unwrap().fire());
    });
    assert!(late.take().unwrap().answer(Ok(bytes(allowance()))));
    rt.update(|s, tx| {
        route::poll(s, tx);
        assert_eq!(s.panes.sign_ins.cost.balance(), &BalanceState::Pending);
        assert!(transport(s).requests.is_empty());
        assert_eq!(list_sequence(s), sequence);
    });

    in_window(&mut rt, &b, |s, tx| s.press_view(place_key(TITLE), tx));
    // A window that comes back to the list reads it once more, because no watch
    // tells of the logins that another computer hides.
    let sequence = sequence + 1;
    rt.update(|s, tx| {
        route::poll(s, tx);
        assert_eq!(list_sequence(s), sequence);
        list(s, vec![listed_key()]);
        route::poll(s, tx);
        answer_status(s, tx);
        late = Some(transport(s).take_request("allowance.left", json!({"credentials": [KEY]})));
    });
    assert!(rt.request_close_window(&b));
    assert_listing(&rt.state, &listing);
    assert_eq!(
        rt.state.panes.sign_ins.cost.balance(),
        &BalanceState::Pending
    );
    assert!(!transport(&mut rt.state).wakes.last_mut().unwrap().fire());
    assert!(late.unwrap().answer(Ok(bytes(allowance()))));
    rt.update(|s, tx| {
        route::poll(s, tx);
        assert_eq!(s.panes.sign_ins.cost.balance(), &BalanceState::Pending);
        assert!(transport(s).requests.is_empty());
        assert_eq!(list_sequence(s), sequence);
    });
}
