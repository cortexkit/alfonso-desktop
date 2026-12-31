//! Pictures of a login that another computer keeps, changed from here: its
//! open row, what it says while the person is asked and after the answer, and
//! why nothing can be pressed. The rows and answers are made up in the shape
//! of the vault's recordings. The windows only look: the presses go through a
//! gate of the picture's own, and nothing runs the calls they make.

use alfonso_core::gate::{Gate, Press};
use alfonso_core::sign_ins::state::{
    Effect, HomeCall, HomeLink, Input, Reach, RowKey, RowWrite, State as Vault, WriteId,
};
use alfonso_core::wire::computers::{Candidate, Candidates};
use alfonso_core::wire::conn::{PairedError, PairedFailure};
use serde_json::{Value, json};

use super::{Preview, connector, inventory, show};
use crate::state::App;

const HOME: &str = "sample-home";
const CLAUDE: &str = "copy";
const GOOGLE: &str = "antigravity-copy";
const LONG: &str = "LongUnbrokenNameToCheckThatTheControlsStillHaveRoom";

pub(crate) const SCENES: &[crate::Scene] = &[
    ("sign-ins-home-opened", |s| {
        opened(s, CLAUDE);
    }),
    // Before that computer answered: the buttons stand grey in their places.
    ("sign-ins-home-reading", |s| {
        page(s, CLAUDE);
        let _ = asked(&mut s.panes.sign_ins.vault);
    }),
    ("sign-ins-home-problem", |s| {
        opened(s, GOOGLE);
    }),
    ("sign-ins-home-plan", |s| {
        let key = opened(s, CLAUDE);
        assert!(s.panes.sign_ins.vault.open_plan_picker(&key));
        s.panes.sign_ins.tier = Some("max_5x".into());
    }),
    ("sign-ins-home-checking", |s| {
        let key = opened(s, CLAUDE);
        sign_out(&mut s.panes.sign_ins.vault, &key);
    }),
    ("sign-ins-home-changed", |s| {
        let key = opened(s, CLAUDE);
        let write = sign_out(&mut s.panes.sign_ins.vault, &key);
        let done = json!({"result": {"state_changed": true, "handles_revoked": 0,
            "intent_cleared": false}});
        answered(s, write, &done);
        let mut after = home_row(&claude());
        after["status"]["state"] = json!("signed_out");
        read(&mut s.panes.sign_ins.vault, &[after]);
    }),
    ("sign-ins-home-refused", |s| {
        let key = opened(s, CLAUDE);
        let write = sign_out(&mut s.panes.sign_ins.vault, &key);
        let refused = json!({"result": {"error": {"code": "approval_unavailable",
            "class": "transient", "reason": "no_key",
            "message": "The other computer doesn’t have this app’s approval key yet."}}});
        answered(s, write, &refused);
    }),
    ("sign-ins-home-changed-meanwhile", |s| {
        let key = opened(s, CLAUDE);
        let write = sign_out(&mut s.panes.sign_ins.vault, &key);
        let refused = json!({"result": {"error": {"code": "row_changed", "class": "permanent"}}});
        answered(s, write, &refused);
        read(&mut s.panes.sign_ins.vault, &[home_row(&claude())]);
    }),
    ("sign-ins-home-no-answer", |s| {
        opened(s, CLAUDE);
        let vault = &mut s.panes.sign_ins.vault;
        let _ = vault.follow_homes([(HOME.into(), Reach::Offered(2))].into());
        let _ = vault.follow_homes([(HOME.into(), Reach::Offered(3))].into());
        let (to, id, number) = asked_over(vault, 4);
        let lost = PairedError::Failed(PairedFailure::TimedOut);
        vault.home_read_reply(&to, &id, number, Err(&lost));
    }),
    ("sign-ins-home-away", |s| {
        page(s, CLAUDE);
        let vault = &mut s.panes.sign_ins.vault;
        let _ = vault.follow_homes([(HOME.into(), Reach::Away)].into());
    }),
    ("sign-ins-home-remove", |s| {
        let key = opened(s, CLAUDE);
        s.panes.sign_ins.remove = Some(key);
    }),
    ("sign-ins-home-long", |s| {
        page_named(s, GOOGLE, LONG);
        let now = s.fleet_model().now;
        let vault = &mut s.panes.sign_ins.vault;
        let mut row = home_row(&google());
        row["condition"]["since_ms"] = json!(now);
        row["name"] = json!(format!("Antigravity{LONG}"));
        row["plan"]["name"] = json!(format!("Plan{LONG}"));
        read(vault, &[row]);
    }),
];

/// What this computer's vault lists: copies of two logins that the other
/// computer keeps, among its own.
fn claude() -> Value {
    let mut row = connector(
        CLAUDE,
        "Claude",
        "ai_models",
        "ok",
        Some("anthropic"),
        false,
    );
    row["plan"] = json!({"tier": "max_20x", "name": "Max 20x", "source": "detected"});
    row
}

fn google() -> Value {
    let mut row = connector(
        GOOGLE,
        "Antigravity",
        "ai_models",
        "ok",
        Some("google"),
        false,
    );
    row["groups"] = json!(["antigravity-native", "llm-provider"]);
    row["plan"] = json!({"tier": "pro", "name": "Pro", "source": "operator"});
    row["condition"] = json!({"reason": "provider_verification_required", "since_ms": 1,
        "action_url": "https://accounts.google.com/"});
    row
}

/// `row` as this computer's vault lists its copy.
fn copy(row: Value) -> Value {
    copy_of(row, HOME)
}

fn copy_of(mut row: Value, home: &str) -> Value {
    row["home_computer"] = json!(format!("fed-computer:{home}"));
    row["incarnation"] = json!("copy");
    row["setup"] = json!([{"step": "home", "state": "done"}]);
    row
}

/// The same login as its own computer's vault lists it for a desktop app.
fn home_row(row: &Value) -> Value {
    let mut row = row.clone();
    row["permission_labels"] = json!([]);
    row
}

fn page(s: &mut App, open: &str) {
    page_named(s, open, "Mac Studio");
}

/// The page with both copies, `open` opened, and the computer that keeps them
/// called `name`.
fn page_named(s: &mut App, open: &str, name: &str) {
    show(s, Preview::Rest);
    let now = s.fleet_model().now;
    s.data.computers.read = Some(Ok(Candidates {
        registry: "synced".into(),
        devices: vec![Candidate {
            fingerprint: HOME.into(),
            name: name.into(),
            platform: "macos".into(),
            state: "paired".into(),
            online: None,
            last_seen_ms: None,
        }],
        automatic_shares: None,
    }));
    s.data.follow_computer_names();
    let mut google = copy(google());
    google["condition"]["since_ms"] = json!(now);
    let mut rows = vec![copy(claude()), google];
    let own = super::rows(Preview::Rest, 0);
    rows.extend(
        own.into_iter()
            .filter(|row| !matches!(row["id"].as_str(), Some("claude" | "copy"))),
    );
    let mut vault = inventory(rows, false);
    assert!(vault.open_row(open));
    s.panes.sign_ins.vault = vault;
}

/// The page with `open` opened and its login read.
fn opened(s: &mut App, open: &str) -> RowKey {
    page(s, open);
    let now = s.fleet_model().now;
    let vault = &mut s.panes.sign_ins.vault;
    let mut google = home_row(&google());
    google["condition"]["since_ms"] = json!(now);
    read(vault, &[home_row(&claude()), google]);
    vault.home_key(open).expect("the login was read")
}

fn asked(vault: &mut Vault) -> (HomeLink, String, u64) {
    asked_over(vault, 1)
}

/// The read that the open copy owes over the link `link`.
fn asked_over(vault: &mut Vault, link: u64) -> (HomeLink, String, u64) {
    let (_, effects) = vault.follow_homes([(HOME.into(), Reach::Offered(link))].into());
    let read = effects.into_iter().find_map(|effect| match effect {
        Effect::AtHome {
            to,
            call: HomeCall::Read { id, read },
        } => Some((to, id, read)),
        _ => None,
    });
    read.expect("the open copy's login is read")
}

fn read(vault: &mut Vault, rows: &[Value]) {
    let (to, id, number) = asked(vault);
    let reply = json!({"result": {"rows": rows}}).to_string();
    vault.home_read_reply(&to, &id, number, Ok(reply.as_bytes()));
}

/// Presses Sign out twice through a gate that only this picture has. What it
/// would send is dropped here.
fn sign_out(vault: &mut Vault, key: &RowKey) -> WriteId {
    let began = std::time::Instant::now();
    let mut gate = Gate::default();
    gate.set_active(0, true, began);
    let now = began + std::time::Duration::from_secs(5);
    let mut press = || {
        vault.press_row(
            key,
            RowWrite::SignOut,
            Input {
                gate: &mut gate,
                press: Press::Direct,
                now,
            },
        )
    };
    assert!(press().is_none());
    match press() {
        Some(Effect::AtHome {
            call: HomeCall::Change { write, .. },
            ..
        }) => write,
        _ => panic!("the second press signs out"),
    }
}

fn answered(s: &mut App, write: WriteId, reply: &Value) {
    let reply = reply.to_string();
    let _ = s
        .panes
        .sign_ins
        .vault
        .home_change_reply(write, Ok(reply.as_bytes()));
}

/// Lists a copy of a Claude login here that the computer `home` keeps, in a
/// window whose calls go out as the app's do.
#[cfg(test)]
pub(crate) fn listed_here(s: &mut App, home: &str) {
    let state = &mut *s.panes.sign_ins;
    state.vault = inventory(vec![copy_of(claude(), home)], false);
    state.run_effect = Some(crate::panes::sign_ins::route::dispatch);
}

/// The list of the vault that keeps that login, in `state` and saved as
/// `incarnation`.
#[cfg(test)]
pub(crate) fn listed_there(state: &str, incarnation: &str) -> Value {
    let mut row = home_row(&claude());
    row["status"]["state"] = json!(state);
    row["incarnation"] = json!(incarnation);
    json!({"result": {"rows": [row]}})
}
