//! The account-order scenes hand their window Routing's accounts without a
//! read: over several polls the window sends none, even when the person
//! uses it and the link is up, and its visit keeps the scene's accounts.

use std::time::Instant;

use alfonso_core::gate::Gate;
use alfonso_core::wire::Link;

use super::*;
use crate::screen_tests::{settle, window_of};
use crate::source::settings_reads::Request;
use crate::source::settings_reads::accounts::Inventory;

/// How many elements of the window read exactly `words`.
fn shows(rt: &rune::Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .count()
}

/// Each scene's window, made one the person uses and linked so a read
/// would go out, polls several times and sends no read of Routing's
/// accounts. Its visit to the order holds the scene's accounts as its
/// latest good read and names, and draws them: the rows and the sheet as
/// the scene sets them.
#[test]
fn a_window_holding_a_scenes_accounts_sends_no_read() {
    for state in [
        State::NoPreference,
        State::Pick,
        State::Set,
        State::Rows,
        State::Refused,
    ] {
        let mut rt = window_of((1280., 800.));
        rt.update(|s, _| {
            s.settings_reads.calls = Some(Vec::new());
            s.settings_reads.now = Some(Instant::now());
            *s.data.link = Link::Connected {
                modules: 5,
                ready: 5,
            };
            show(s, state);
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        });
        for _ in 0..6 {
            rt.update(|s, _| s.wake_for_poll());
            settle(&mut rt, 3);
        }
        let reads = rt
            .state
            .settings_reads
            .calls
            .as_deref()
            .unwrap_or_default()
            .iter()
            .filter(|call| matches!(call, Request::AccountChoices(_)))
            .count();
        assert_eq!(reads, 0, "{state:?}: no read of Routing's accounts");
        let key = DraftKey::new(rework::ROUTING, Level::User);
        let owner = Driver::owner(&rt.state, crate::state::FIRST);
        let visit = Driver::accounts(&rt.state.data, owner, &key, ORDER)
            .unwrap_or_else(|| panic!("{state:?}: the window visits the order"));
        assert!(
            matches!(visit.inventory, Inventory::Listed { .. }) && visit.named.is_some(),
            "{state:?}: the visit holds the scene's accounts, not {:?}",
            visit.inventory
        );
        match state {
            State::Set => {
                assert_eq!(shows(&rt, "Example Workspace"), 1, "{state:?}");
                assert_eq!(shows(&rt, "alex@example.com"), 1, "{state:?}");
            }
            State::Pick => {
                assert!(
                    account_pick::add_as_drawn(&rt.state, crate::state::FIRST)
                        .is_some_and(|(account, _)| account == WORKSPACE),
                    "{state:?}: the workspace is picked"
                );
            }
            State::Rows => {
                assert_eq!(shows(&rt, "Unavailable"), 1, "{state:?}");
                assert_eq!(shows(&rt, "Not listed"), 1, "{state:?}");
            }
            State::Refused => {
                assert_eq!(shows(&rt, account_pick::ALREADY_LISTED), 2, "{state:?}");
                assert!(
                    account_pick::add_as_drawn(&rt.state, crate::state::FIRST)
                        .is_some_and(|(account, _)| account == PERSONAL),
                    "{state:?}: the personal account is picked"
                );
            }
            State::NoPreference | State::Route => {}
        }
    }
}
