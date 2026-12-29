//! Pictures of a saved key's cost and the dialog that changes it:
//! DeepSeek's key for models and search, opened under AI models, with each
//! cost its row can show, and the dialog with each choice. Every row here
//! is made up for the picture and read through the live decoders. No scene
//! installs a route, and the window only looks. A scene reads no balance,
//! so the rows that could show how much is left show the allowance alone.

use alfonso_core::sign_ins::state::{Effect, State as Vault};
use alfonso_core::sign_ins::uses::{Listing, Section};
use alfonso_core::wire::connectors::cost::Unit;
use alfonso_core::wire::spend_limits::{Read, status_reply};
use serde_json::{Value, json};

use super::shared::{self, DEEPSEEK};
use super::withdrawn::withdraw;
use super::{Preview, State, inventory_and_watch, providers};
use crate::panes::sign_ins::cost_edit::{self, Pick};
use crate::shown::Shown;
use crate::state::App;

/// The cost a row has, by its name here.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cost {
    /// Pay per use by the type of key, the vault's default.
    Default,
    /// Pay per use with a $5.00 monthly allowance the person set.
    Dollars,
    /// Pay per use with 1,000 free requests a month.
    Requests,
    /// Covered by a plan, as the person set it.
    Covered,
    /// The vault says nothing of the key's cost.
    Unknown,
    /// Nor of this one's, which is shared with the person's other computers.
    Shared,
}

/// What the dialog shows over the row, if it is open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Row,
    /// The choice the person made: the radio choice, and the allowance's
    /// tick, amount and unit.
    Edit(Pick, bool, &'static str, Unit),
    /// The saved setting, then a list in which the key changed.
    Changed,
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("key-cost-normal", |s| {
        show(s, Cost::Default, Look::Row, false)
    }),
    ("key-cost-balance", |s| {
        show(s, Cost::Dollars, Look::Row, false)
    }),
    ("key-cost-unit", |s| {
        show(s, Cost::Requests, Look::Row, false)
    }),
    ("key-cost-covered", |s| {
        show(s, Cost::Covered, Look::Row, false)
    }),
    ("key-cost-unknown", |s| {
        show(s, Cost::Unknown, Look::Row, false)
    }),
    ("key-cost-amount", |s| {
        let look = Look::Edit(Pick::PayPerUse, true, "5.00", Unit::Usd);
        show(s, Cost::Default, look, false);
    }),
    ("key-cost-invalid", |s| {
        let look = Look::Edit(Pick::PayPerUse, true, "0.001", Unit::Usd);
        show(s, Cost::Default, look, false);
    }),
    ("key-cost-plain", |s| {
        let look = Look::Edit(Pick::PayPerUse, false, "5.00", Unit::Usd);
        show(s, Cost::Dollars, look, false);
    }),
    ("key-cost-plan", |s| {
        let look = Look::Edit(Pick::Covered, true, "5.00", Unit::Usd);
        show(s, Cost::Dollars, look, false);
    }),
    ("key-cost-reset", |s| {
        let look = Look::Edit(Pick::Default, true, "5.00", Unit::Usd);
        show(s, Cost::Dollars, look, false);
    }),
    ("key-cost-changed", |s| {
        show(s, Cost::Dollars, Look::Changed, false)
    }),
    // A key shared with the person's other computers, whose cost nobody has
    // said.
    ("key-cost-shared", |s| {
        show(s, Cost::Shared, Look::Row, false)
    }),
    ("key-cost-shared-edit", |s| {
        let look = Look::Edit(Pick::PayPerUse, true, "5.00", Unit::Usd);
        show(s, Cost::Shared, look, false);
    }),
    ("key-cost-shared-counted", |s| {
        show(s, Cost::Shared, Look::Row, false);
        hold_limits(s, Limits::Counted(DEEPSEEK));
    }),
    ("key-cost-shared-uncounted", |s| {
        show(s, Cost::Shared, Look::Row, false);
        hold_limits(s, Limits::Uncounted(DEEPSEEK));
    }),
    // While Model Catalog has withdrawn its list of models and prices.
    ("key-cost-withdrawn", |s| {
        withdrawn(s, Cost::Default, Pick::PayPerUse)
    }),
    ("key-cost-withdrawn-remove", |s| {
        withdrawn(s, Cost::Dollars, Pick::Default)
    }),
    // Long words, drawn so they can be looked at.
    ("key-cost-long-words", |s| {
        let look = Look::Edit(Pick::PayPerUse, true, "1234567.89", Unit::Usd);
        show(s, Cost::Dollars, look, true);
    }),
];

/// A word too long for any line it stands in.
const LONG: &str = "ExtremelyLongUnbrokenNameToCheckThatEveryLineStillHasRoom";

/// The made-up vault, with DeepSeek's key costing `cost`; with long words,
/// its name and label are too long for the dialog's title.
fn rows(s: &App, cost: Cost, long: bool, incarnation: &str) -> Vec<Value> {
    let mut rows = shared::rows(s.fleet_model().now);
    for row in &mut rows {
        if row["id"] != DEEPSEEK {
            continue;
        }
        row["incarnation"] = json!(incarnation);
        let (basis, source, allowance) = match cost {
            Cost::Default => (Some("metered_api"), Some("method"), None),
            Cost::Dollars => (
                Some("metered_api"),
                Some("override"),
                Some(json!({"amount": "5.00", "unit": "usd"})),
            ),
            Cost::Requests => (
                Some("metered_api"),
                Some("override"),
                Some(json!({"amount": "1000", "unit": "request"})),
            ),
            Cost::Covered => (Some("subscription_included"), Some("override"), None),
            Cost::Unknown | Cost::Shared => (None, None, None),
        };
        if let Some(basis) = basis {
            row["charge_basis"] = json!(basis);
        }
        if let Some(source) = source {
            row["charge_basis_source"] = json!(source);
        }
        if let Some(allowance) = allowance {
            row["charge_allowance"] = allowance;
        }
        if cost == Cost::Shared {
            row["sync"] = synced();
        }
        if long {
            row["name"] = json!(format!("DeepSeek{LONG}"));
            row["label"] = json!(format!("work{LONG}"));
        }
    }
    rows
}

/// The one version of a key the vault keeps in step across computers.
pub(super) fn synced() -> Value {
    json!({"items": [{
        "item_id": "11111111111111111111111111111111", "version": 1,
        "owner": "00000000000000000000000000000009", "created_at_ms": 1, "in_use": true,
    }]})
}

/// What Spending Tracker counted this month for the key of a picture.
#[derive(Clone, Copy)]
pub(super) enum Limits {
    /// It had no paid call.
    NotUsed,
    /// Calls that a limit counts.
    Counted(&'static str),
    /// Calls that none does.
    Uncounted(&'static str),
}

/// Gives the page Spending Tracker's recorded status, with the key in the
/// place of the one it was recorded for.
pub(super) fn hold_limits(s: &mut App, limits: Limits) {
    let mut exchange: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/budget-unknown-payer-v1/one-key.json"
    ))
    .expect("the recording is JSON");
    let reply = &mut exchange["reply"]["result"];
    match limits {
        Limits::NotUsed => {}
        Limits::Counted(key) => {
            let mut spent = reply["overall"].clone();
            spent["month"]["priced_nanos"] = json!(1_250_000_000);
            reply["sign_in"][key] = spent;
        }
        Limits::Uncounted(key) => reply["unknown_payer"][0]["credential_id"] = json!(key),
    }
    let body = serde_json::to_vec(&exchange["reply"]).expect("a value is JSON");
    let (status, _) = status_reply(&body).expect("the recorded status reads");
    Shown::apply(&mut s.data.spending, |held| {
        held.take(Ok(Read {
            status,
            events: Vec::new(),
            cursor: None,
            unreadable: Vec::new(),
        }))
    });
}

/// The saving of the key the scene lists first, and the one a later list
/// says replaced it.
const FIRST: &str = "00000000000000000000000000000001";
const LATER: &str = "00000000000000000000000000000002";

fn show(s: &mut App, cost: Cost, look: Look, long: bool) {
    shared::show(s, shared::Look::Models);
    let (mut vault, watch) = inventory_and_watch(rows(s, cost, long, FIRST), false, providers());
    assert!(vault.open_row(DEEPSEEK));
    *s.panes.sign_ins = State {
        vault,
        preview: Some(Preview::Rest),
        opened_in: Some(Listing::new(Section::AiModels, DEEPSEEK)),
        ..State::default()
    };
    let state = &mut *s.panes.sign_ins;
    state.cost.accept_scene_list(&state.vault);
    if cost == Cost::Shared {
        hold_limits(s, Limits::NotUsed);
    }
    match look {
        Look::Row => {}
        Look::Edit(pick, ticked, amount, unit) => {
            cost_edit::open_in_scene(s, DEEPSEEK);
            cost_edit::scene_edit(s, pick, ticked, amount, unit);
        }
        Look::Changed => {
            cost_edit::open_in_scene(s, DEEPSEEK);
            // Another saving of the key replaced the one the dialog opened
            // for; the scene's first poll finds its opening gone.
            let rows = rows(s, cost, long, LATER);
            relist(&mut s.panes.sign_ins.vault, watch, rows);
        }
    }
}

/// The dialog opened while the model list is withdrawn, with `pick` chosen
/// and a $5.00 allowance typed.
fn withdrawn(s: &mut App, cost: Cost, pick: Pick) {
    show(s, cost, Look::Row, false);
    let rows = rows(s, cost, false, FIRST);
    let state = &mut *s.panes.sign_ins;
    withdraw(&mut state.vault, rows);
    state.cost.accept_scene_list(&state.vault);
    cost_edit::follow_model_list(s);
    cost_edit::open_in_scene(s, DEEPSEEK);
    cost_edit::scene_edit(s, pick, true, "5.00", Unit::Usd);
}

/// The vault's list again after its watch said it changed.
fn relist(
    vault: &mut Vault,
    watch: alfonso_core::sign_ins::state::InventoryWatch,
    rows: Vec<Value>,
) {
    let body = br#"{"kind":"changed","epoch":"scene","seq":2,"version":"2"}"#;
    let Some(Effect::Read(read)) = vault.inventory_notice(watch, body) else {
        unreachable!("a change notice reads the list again");
    };
    let reply = serde_json::to_vec(&json!({"result": {"rows": rows}})).unwrap();
    vault.read_reply(&read, Ok(&reply));
}
