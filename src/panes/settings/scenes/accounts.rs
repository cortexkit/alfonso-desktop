//! Scenes of the preferred account order on AI Model Routing's own pages,
//! one for each state with a reference picture: Routing's page with account
//! selection above the order (`route`), the default order with no account
//! in it (`none`), the sheet that adds an account with one picked (`pick`),
//! and two accounts added and not reviewed yet (`set`). Two more show what
//! the reference pictures leave out: saved accounts Routing can't use now
//! or no longer lists (`rows`), and the sheet with accounts already on the
//! order and one that can't be used (`refused`).
//!
//! The accounts are synthetic, in the shape of Routing's recorded replies
//! (`fixtures/route-account-choices-v1`), and the scene hands them to the
//! window as if its read had answered: a window drawn for a picture sends
//! no read. Core's rules name every account, so the words are the app's
//! own, not the pictures'.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::wire::account_choices::{Account, Choices, Kind, ProviderAccounts, SignIn};
use alfonso_core::wire::settings::{DraftKey, EditAction, Level};
use serde_json::json;

use super::super::{account_pick, sample};
use super::{capy, rework};
use crate::source::settings_reads::Driver;
use crate::state::App;

/// One state of the order a scene draws.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum State {
    /// Routing's own page, with account selection above the order.
    Route,
    /// The default order's page, with no account in it.
    NoPreference,
    /// The same page with the sheet open and one account picked.
    Pick,
    /// Two accounts added to the default order, not reviewed yet.
    Set,
    /// Saved accounts: one Routing lists, one it can't use now and one it
    /// no longer lists.
    Rows,
    /// The sheet over those saved accounts: two already on the order, one
    /// that can't be used, and one of the others picked.
    Refused,
}

/// The order every provider follows unless it sets its own.
pub(crate) const ORDER: &str = "/accounts/order";
/// The accounts, by the ids Routing gives them.
const PERSONAL: &str = "acct-openai-personal";
const WORKSPACE: &str = "acct-openai-workspace";
const API_KEY: &str = "apikey:openai:team";
const REAUTH: &str = "acct-openai-reauth";
const EXPIRED: &str = "acct-openai-expired";
/// An account the order names that Routing no longer lists.
const RETIRED: &str = "acct-openai-retired";

pub(crate) fn show(s: &mut App, state: State) {
    use State::*;
    let page = match state {
        Route => Page::Module(rework::ROUTING.into()),
        NoPreference | Pick | Set | Rows | Refused => {
            Page::Values(rework::ROUTING.into(), ORDER.into())
        }
    };
    capy::open(s, page, Depth::Advanced, false, true);
    rework::provide_routing(s, false);
    let shown = match state {
        Rows | Refused => rework::saved(
            rework::served(),
            &json!({"accounts": {"order": [WORKSPACE, REAUTH, RETIRED]}}),
        ),
        Route | NoPreference | Pick | Set => sample::with_defaults(rework::served()),
    };
    sample::install(s, shown);
    if state == Route {
        return;
    }
    let key = DraftKey::new(rework::ROUTING, Level::User);
    let owner = Driver::owner(s, s.windows.first_id());
    let listed = match state {
        Rows | Refused => Choices {
            providers: vec![openai(vec![
                personal(),
                workspace(),
                signed_in(
                    REAUTH,
                    seat(Some("sam@example.com"), None, Some("needs_reauth")),
                ),
                signed_in(EXPIRED, seat(None, Some("Example Studio"), Some("expired"))),
                api_key(),
            ])],
        },
        Route | NoPreference | Pick | Set => Choices {
            providers: vec![openai(vec![personal(), workspace(), api_key()])],
        },
    };
    let request = Driver::sample_accounts(&mut s.data, owner, &key, ORDER, &listed);
    match state {
        Pick => account_pick::scene(s, &key, ORDER, request.map(|at| (at, WORKSPACE))),
        Refused => account_pick::scene(s, &key, ORDER, request.map(|at| (at, PERSONAL))),
        Set => {
            s.data
                .settings
                .draft_forms(&key)
                .expect("the draft opens")
                .stage(ORDER, EditAction::Set(json!([WORKSPACE, PERSONAL])));
        }
        Route | NoPreference | Rows => {}
    }
}

fn openai(accounts: Vec<Account>) -> ProviderAccounts {
    ProviderAccounts {
        provider: "openai".into(),
        accounts,
    }
}

/// One sign-in, with what Routing says of it.
fn seat(email: Option<&str>, org_name: Option<&str>, condition: Option<&str>) -> SignIn {
    SignIn {
        email: email.map(str::to_owned),
        org_name: org_name.map(str::to_owned),
        plan: None,
        condition: condition.map(str::to_owned),
    }
}

fn signed_in(id: &str, seat: SignIn) -> Account {
    Account {
        account_id: id.into(),
        kind: Kind::SignIn,
        sign_ins: vec![seat],
    }
}

/// A personal sign-in: named by its email.
fn personal() -> Account {
    signed_in(PERSONAL, seat(Some("alex@example.com"), None, None))
}

/// A workspace two people sign in to: named by its organization, with its
/// seats counted.
fn workspace() -> Account {
    Account {
        account_id: WORKSPACE.into(),
        kind: Kind::SignIn,
        sign_ins: ["seat-one@example.com", "seat-two@example.com"]
            .map(|email| seat(Some(email), Some("Example Workspace"), None))
            .to_vec(),
    }
}

/// An API key Routing says nothing more about: named by its kind, with its
/// exact id.
fn api_key() -> Account {
    Account {
        account_id: API_KEY.into(),
        kind: Kind::ApiKey,
        sign_ins: vec![SignIn::default()],
    }
}

#[cfg(all(test, tests_in = "settings"))]
mod picture_tests;
#[cfg(all(test, tests_in = "settings"))]
mod tests;
