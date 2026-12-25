//! Read-only account dialogs with a fixed reading and clock.

use alfonso_core::panes::quotas::AccountId;
use alfonso_core::wire::quota::{Event, reply};
use alfonso_core::wire::saved_reset::{Attempt, Target, Tone};
use serde_json::{Value, json};

use super::{Dialog, Opened};
use crate::state::App;

const CODEX: &str = "codex-sample";
const CLAUDE: &str = "claude-sample";

fn codex_row() -> Value {
    json!({
        "provider": "codex", "account": CODEX,
        "accountInfo": {"email": "lena.park@example.com", "planType": "pro"},
        "fetchedAt": "2026-12-02T21:51:00Z",
        "usage": {"primary": {"usedPercent": 35.0, "windowMinutes": 10080, "resetsAt": "2026-12-09T05:52:00Z"}},
        "savedResets": {"availableCount": 1, "soonestExpiresAt": "2026-12-26T19:00:00Z"}
    })
}

fn claude_row(done: bool) -> Value {
    let mut row = json!({
        "provider": "claude", "account": CLAUDE,
        "accountInfo": {"email": "x7k2m4pq@privaterelay.example.com", "planType": "max"},
        "fetchedAt": "2026-12-02T21:50:00Z",
        "usage": {
            "primary": {"usedPercent": 100.0, "windowMinutes": 10080, "resetsAt": "2026-12-07T18:52:00Z"},
            "extraRateWindows": [{"id": "fable", "title": "7 Day (Fable)",
                "window": {"usedPercent": 40.0, "windowMinutes": 10080, "resetsAt": "2026-12-07T18:52:00Z"}}]
        },
        "savedResets": {"availableCount": 2, "kinds": [
            {"kind": "weekly", "availableCount": 1, "soonestExpiresAt": "2026-12-10T18:52:00Z"},
            {"kind": "model_weekly", "availableCount": 1, "soonestExpiresAt": "2026-12-14T18:52:00Z"}
        ]}
    });
    if done {
        row["usage"]["primary"]["usedPercent"] = 0.0.into();
        row["usage"]["primary"]["resetsAt"] = "2026-12-09T21:58:00Z".into();
        row["savedResets"]["availableCount"] = 1.into();
        row["savedResets"]["kinds"]
            .as_array_mut()
            .unwrap()
            .remove(0);
    }
    row
}

fn open(s: &mut App, provider: &str, account: Option<&str>, done: bool) {
    crate::live_quotas_scene(s);
    let unread = json!({"provider": "codex", "errorClass": "credential_unusable"});
    s.data.quotas.apply(Event::Read(
        reply(
            &serde_json::to_vec(&json!({
                "result": [codex_row(), unread, claude_row(done)]
            }))
            .unwrap(),
        )
        .unwrap(),
    ));
    s.model.now = chrono::DateTime::parse_from_rfc3339("2026-12-02T21:52:00Z")
        .unwrap()
        .timestamp_millis();
    let entry = s
        .data
        .quotas
        .entries
        .iter()
        .find(|entry| entry.provider == provider && entry.account.as_deref() == account)
        .expect("the staged account has a reading");
    let id = AccountId::from(entry);
    s.open_dialog(
        s.windows.first_id(),
        Dialog::UsageAccount(Box::new(Opened::for_scene(2, id))),
    );
}

fn weekly() -> Target {
    Target {
        provider: "claude".into(),
        account: CLAUDE.into(),
        person: None,
        kind: Some("weekly".into()),
    }
}

pub(crate) fn codex(s: &mut App) {
    open(s, "codex", Some(CODEX), false);
}

pub(crate) fn claude(s: &mut App) {
    open(s, "claude", Some(CLAUDE), false);
}

pub(crate) fn holding(s: &mut App) {
    claude(s);
    s.panes.quotas.preview = Some((weekly(), 0.6));
}

pub(crate) fn done(s: &mut App) {
    open(s, "claude", Some(CLAUDE), true);
    s.data.saved_resets.attempts.insert(
        weekly().key(),
        Attempt::Ended {
            text: "Reset. This account’s weekly limit starts over now.".into(),
            tone: Tone::Done,
        },
    );
}

pub(crate) fn unread(s: &mut App) {
    open(s, "codex", None, false);
}

/// The account dialog's pictures, joined to the rest in `scene_table`.
pub(crate) const SCENES: &[crate::Scene] = &[
    ("usage-account-codex", codex),
    ("usage-account-claude", claude),
    ("usage-account-holding", holding),
    ("usage-account-done", done),
    ("usage-account-unread", unread),
];
