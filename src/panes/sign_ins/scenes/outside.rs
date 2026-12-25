//! Disconnected pictures of what Service Connections adds to Sign-ins &
//! keys: a search key's searches this month and its monthly limit, the
//! limit's form, the Bots group, and the sentence when Service Connections
//! can't be read. The overview is the pinned sample
//! (`fixtures/connections-app-v1.4`), its rows renamed for the picture, read
//! through the live decoder; the window never substitutes it for a read.

use alfonso_core::panes::connections::LimitForm;
use alfonso_core::wire::connections::{LimitRefusal, decode_overview};
use chrono::{Datelike, TimeZone};
use rune::TextEdit;
use serde_json::{Value, json};

use super::super::outside::LimitEdit;
use super::{Preview, State, TITLE, connector, inventory};
use crate::state::App;

const OVERVIEW: &[u8] = include_bytes!("../../../../fixtures/connections-app-v1.4/overview.json");

/// What a picture shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::panes::sign_ins) enum Look {
    /// A search key opened, with no monthly limit.
    Search,
    /// A search key opened, with a limit.
    Limit,
    /// A bot opened.
    Bot,
    /// The limit's form open, a number typed.
    Form,
    /// The limit's form after Service Connections couldn't save it.
    Refused,
    /// Service Connections couldn't be read, and nothing is held.
    Unread,
    /// Long words in every place a name goes, a search key and a bot open.
    Long,
}

/// The sample overview, changed by `change`, as a read of it answered.
pub(crate) fn hold_overview(s: &mut App, change: impl FnOnce(&mut Value)) {
    let mut body: Value = serde_json::from_slice(OVERVIEW).expect("the sample overview");
    change(&mut body);
    let overview = decode_overview(&serde_json::to_vec(&body).expect("a sample overview"))
        .expect("the sample overview reads");
    s.data.connections.overview = Some(overview);
}

/// Gives the vault the list `rows`, for another page's picture that names a
/// sign-in from it.
pub(crate) fn hold_rows(s: &mut App, rows: Vec<Value>) {
    s.panes.sign_ins.vault = inventory(rows, false);
}

/// A sign-in to an account, as the vault lists it.
pub(crate) fn account(id: &str, name: &str, identity: &str) -> Value {
    let mut row = connector(id, name, "other", "ok", None, false);
    row["identity"] = json!(identity);
    row
}

/// A key kept under `name`, as the vault lists it.
#[cfg(test)]
pub(crate) fn key(id: &str, name: &str) -> Value {
    connector(id, name, "other", "ok", None, true)
}

/// The id of the scene fleet's Alfonso named `name`.
fn agent(s: &App, name: &str) -> String {
    s.model
        .agents
        .iter()
        .find(|agent| agent.name == name)
        .map_or_else(|| name.to_owned(), |agent| agent.id.clone())
}

/// Midnight UTC on the 1st of the month after `now`'s.
fn next_month(now: i64) -> i64 {
    let Some(at) = chrono::Utc.timestamp_millis_opt(now).single() else {
        return now;
    };
    let (year, month) = if at.month() == 12 {
        (at.year() + 1, 1)
    } else {
        (at.year(), at.month() + 1)
    };
    chrono::Utc
        .with_ymd_and_hms(year, month, 1, 0, 0, 0)
        .single()
        .map_or(now, |at| at.timestamp_millis())
}

pub(in crate::panes::sign_ins) fn show(s: &mut App, look: Look) {
    s.windows.scene_mut().gate.look_only();
    let place = s
        .views()
        .iter()
        .find(|view| view.template_name() == TITLE)
        .expect("Sign-ins & keys is a place")
        .id
        .clone();
    s.show_view(&place);
    let long = look == Look::Long;
    let tail = "WithANameLongEnoughToRunPastTheEdgeOfItsRow";
    let mut claude = connector(
        "claude",
        "Claude",
        "ai_models",
        "ok",
        Some("anthropic"),
        false,
    );
    claude["plan"] = json!({"tier":"max_20x","source":"detected"});
    let openai = connector("openai", "OpenAI", "ai_models", "ok", Some("openai"), true);
    let brave_name = if long {
        format!("Brave Search{tail}")
    } else {
        "Brave Search".to_owned()
    };
    let brave = connector("apikey:brave", &brave_name, "search", "ok", None, true);
    let exa = connector("apikey:exa", "Exa", "search", "ok", None, true);
    let mut vault = inventory(vec![claude, openai, brave, exa], false);
    if look != Look::Bot && look != Look::Unread {
        assert!(vault.open_row("apikey:brave"));
    }
    let now = s.fleet_model().now;
    let (clio, alma) = (agent(s, "Clio"), agent(s, "Alma"));
    if long {
        for one in &mut s.model.agents {
            one.name = format!("{}{tail}", one.name);
        }
    }
    let (used, limit) = match look {
        Look::Limit => (640, Some(1000)),
        _ => (214, None),
    };
    if look == Look::Unread {
        s.data.connections.overview = None;
        s.data.connections.failed = true;
    } else {
        hold_overview(s, |body| {
            body["connections"] = json!([
                {"connection_id": "brave", "app_key": "brave_rest", "owner": "direct",
                 "credential": "apikey:brave", "state": "active"},
                {"connection_id": "exa", "app_key": "exa_rest", "owner": "direct",
                 "credential": "apikey:exa", "state": "active"},
            ]);
            let month = next_month(now);
            body["search"] = json!([
                {"provider": "brave", "connected": true, "connection_id": "brave",
                 "credential": "apikey:brave", "monthly_limit": limit,
                 "used_this_month": used, "month_starts_again_ms": month},
                {"provider": "exa", "connected": true, "connection_id": "exa",
                 "credential": "apikey:exa", "monthly_limit": null,
                 "used_this_month": 31, "month_starts_again_ms": month},
            ]);
            let repositories = if long {
                json!([
                    format!("ada-example/bakery-orders-{}", tail.to_lowercase()),
                    "ada-example/trail-app",
                    "ada-example/slips"
                ])
            } else {
                json!([
                    "ada-example/bakery-orders",
                    "ada-example/trail-app",
                    "ada-example/slips"
                ])
            };
            body["bots"] = json!([
                {"agent_id": clio, "app": if long { format!("example-clio-{}", tail.to_lowercase()) } else { "example-clio".to_owned() },
                 "credential": "github_app:example-clio", "enabled": true,
                 "proved_at_ms": now - 2 * 3_600_000, "repositories": repositories},
                {"agent_id": alma, "app": "example-alma", "credential": "github_app:example-alma",
                 "enabled": false, "proved_at_ms": null, "repositories": ["ada-example/trail-club"]},
            ]);
        });
    }
    let mut state = State {
        vault,
        preview: Some(Preview::Rest),
        ..State::default()
    };
    if matches!(look, Look::Bot | Look::Long) {
        state.outside.bot_opened = Some(clio);
    }
    if matches!(look, Look::Form | Look::Refused) {
        let search = s
            .data
            .connections
            .overview
            .as_ref()
            .and_then(|overview| overview.search.first())
            .expect("the picture's search provider")
            .clone();
        let mut form = LimitForm::new("apikey:brave", &search);
        if look == Look::Refused {
            assert!(form.send(1, Some(1000)));
            form.answered(1, &Err(LimitRefusal::StoreFailure));
        }
        state.outside.limit = Some(LimitEdit {
            form,
            text: TextEdit::new("1,000"),
        });
    }
    *s.panes.sign_ins = state;
}
