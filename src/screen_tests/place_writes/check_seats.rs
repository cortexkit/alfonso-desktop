//! Saved resets of ChatGPT Business seats: two people's Codex allowances in
//! one workspace, which insula serves as two rows with the same account and
//! their own person (`fixtures/quota-wire-v4`). A press on one
//! seat's control spends only that seat's reset.

use alfonso_core::wire::quota::{Event, reply};
use serde_json::json;

use super::{
    Folder, RESET, Recorded, assistive_reset, change_under, focus, hold_key, press_account,
    reset_button, until, window,
};
use crate::dialog::Dialog;
use crate::state::App;
use crate::views::Component;
use alfonso_core::panes::quotas::{self, AccountId};
use alfonso_core::wire::Op;
use alfonso_core::wire::saved_reset::Target;
use rune::{Key, Runtime};

const SEATS: &[u8] = include_bytes!("../../../fixtures/quota-wire-v4/usage-get-seats.json");
const MERGED: &[u8] = include_bytes!("../../../fixtures/quota-wire-v4/usage-get-merged.json");
const PERSON_REQUIRED: &[u8] =
    include_bytes!("../../../fixtures/quota-wire-v4/error-person_required.json");
const WORKSPACE: &str = "workspace-synthetic-shared";

/// The row of the seat signed in as `email`, and the saved reset it offers.
fn seat(rt: &Runtime<App>, email: &str) -> (AccountId, Target) {
    let s = &rt.state;
    let entry = s
        .data
        .quotas
        .entries
        .iter()
        .find(|e| e.account_info.as_ref().and_then(|i| i.email.as_deref()) == Some(email))
        .unwrap_or_else(|| panic!("no row for {email}"));
    let id = AccountId::from(entry);
    let target = quotas::account_dialog(
        &s.data.quotas,
        &id,
        &Default::default(),
        s.fleet_model().now,
        s.zone(),
    )
    .and_then(|dialog| dialog.first_control().map(|c| c.target.clone()))
    .expect("the seat offers its saved reset");
    (id, target)
}

/// A Usage window whose Codex rows are the two seats.
fn seats_window(folder: &Folder, calls: &Recorded) -> Runtime<App> {
    let mut rt = window(
        folder,
        Component::Quotas,
        (1728., 1080.),
        calls.sender(|_, _| Some(Ok(RESET.to_vec()))),
        false,
    );
    change_under(&mut rt, Component::Quotas, |s| {
        s.data.quotas.apply(Event::Read(reply(SEATS).unwrap()));
    });
    rt
}

/// Opens the seat `id`'s dialog and gives its reset control the keyboard.
fn open_seat(rt: &mut Runtime<App>, id: &AccountId, target: &Target) {
    if rt.state.windows.first().dialog.is_some() {
        super::tap(rt, Key::Escape);
    }
    press_account(rt, id);
    let button = reset_button(rt, target);
    rt.update(|_, tx| tx.focus_when_shown(&button, true));
    until(rt, "the seat's reset button has the keyboard", |rt| {
        focus(rt, &button)
    });
}

/// The params of each saved reset sent, without its request id.
fn sent(calls: &Recorded) -> Vec<serde_json::Value> {
    calls
        .requests()
        .into_iter()
        .map(|(op, mut params)| {
            assert_eq!(op, Op::InsulaUseSavedReset);
            params.as_object_mut().unwrap().remove("request_id");
            params
        })
        .collect()
}

#[test]
fn a_held_seat_reset_names_that_seat_and_passes_only_its_operation() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = seats_window(&folder, &calls);
    let (_, first) = seat(&rt, "first@example.com");
    let (second_id, second) = seat(&rt, "second@example.com");
    assert_ne!(first.operation(), second.operation());
    open_seat(&mut rt, &second_id, &second);
    assert!(
        matches!(rt.state.windows.first().dialog.as_ref(), Some(Dialog::UsageAccount(opened)) if opened.id == second_id)
    );
    hold_key(&mut rt);
    assert_eq!(
        sent(&calls),
        [
            json!({"account": WORKSPACE, "person_id": "person-synthetic-second", "provider": "codex"})
        ]
    );
    assert_eq!(crate::gate::take_authorized(), [second.operation()]);
}

#[test]
fn a_screen_reader_readying_one_seat_does_not_spend_the_other() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = seats_window(&folder, &calls);
    let (first_id, first) = seat(&rt, "first@example.com");
    let (second_id, second) = seat(&rt, "second@example.com");
    open_seat(&mut rt, &first_id, &first);
    assistive_reset(&mut rt, &first);
    open_seat(&mut rt, &second_id, &second);
    assistive_reset(&mut rt, &second);
    assert_eq!(sent(&calls), Vec::<serde_json::Value>::new());
    crate::source::screen_reader::played::person_agrees(&mut rt);
    assistive_reset(&mut rt, &second);
    assert_eq!(sent(&calls), Vec::<serde_json::Value>::new());
    assistive_reset(&mut rt, &second);
    assert_eq!(
        sent(&calls),
        [
            json!({"account": WORKSPACE, "person_id": "person-synthetic-second", "provider": "codex"})
        ]
    );
}

/// The workspace is still one row here when insula has split it into
/// seats: insula refuses the reset that names no person. The app says so,
/// reads the quotas once to show the seats, and sends no reset again.
#[test]
fn a_reset_refused_for_naming_no_person_reads_the_seats_once_and_sends_nothing_more() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = window(
        &folder,
        Component::Quotas,
        (1728., 1080.),
        calls.sender(|op, _| {
            Some(match op {
                Op::InsulaUsageGet => Ok(SEATS.to_vec()),
                _ => Err(subc_client_rs::CallError::Module(
                    serde_json::from_slice(PERSON_REQUIRED).unwrap(),
                )),
            })
        }),
        false,
    );
    change_under(&mut rt, Component::Quotas, |s| {
        s.data.quotas.apply(Event::Read(reply(MERGED).unwrap()));
    });
    let (workspace_id, workspace) = seat(&rt, "first@example.com");
    assert_eq!(workspace.person, None);
    open_seat(&mut rt, &workspace_id, &workspace);
    hold_key(&mut rt);
    let attempt = rt
        .state
        .data
        .saved_resets
        .attempts
        .get(&workspace.key())
        .cloned();
    assert_eq!(
        attempt,
        Some(alfonso_core::wire::saved_reset::Attempt::Ended {
            text: alfonso_core::wire::saved_reset::SEATS_SPLIT.into(),
            tone: alfonso_core::wire::saved_reset::Tone::Failed,
        })
    );
    super::wait(&mut rt, 4.);
    // The read brought the seats, so the one row is gone, but the account
    // isn't: the open dialog still says how the reset ended.
    assert!(
        super::top_of(&rt, alfonso_core::wire::saved_reset::SEATS_SPLIT).is_some(),
        "the refusal's sentence left the screen"
    );
    assert!(super::top_of(&rt, quotas::ACCOUNT_GONE).is_none());
    assert!(
        matches!(rt.state.windows.first().dialog.as_ref(), Some(Dialog::UsageAccount(opened)) if opened.id == workspace_id)
    );
    let requests = calls.requests();
    assert_eq!(
        requests
            .iter()
            .map(|(op, params)| {
                let mut params = params.clone();
                params.as_object_mut().unwrap().remove("request_id");
                (*op, params)
            })
            .collect::<Vec<_>>(),
        [
            (
                Op::InsulaUseSavedReset,
                json!({"account": WORKSPACE, "provider": "codex"})
            ),
            (Op::InsulaUsageGet, json!({})),
        ]
    );
    let seats = rt
        .state
        .data
        .quotas
        .entries
        .iter()
        .filter(|e| e.account.as_deref() == Some(WORKSPACE))
        .map(|e| e.person_id.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        seats,
        [
            Some("person-synthetic-first".to_string()),
            Some("person-synthetic-second".to_string())
        ]
    );
}
