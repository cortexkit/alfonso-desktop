//! Pictures of keeping a saved key or a secret on this computer alone while
//! keys and secrets sync: the list with a kept key and a synced one, each
//! open row's button, the question before keeping the synced key here, the
//! Secrets page with a kept secret, and the vault's refusal of a synced key
//! whose copies changed meanwhile, replayed from its recorded reply.
//! The rows take the names and shapes of the vault's recorded
//! `connectors.list` and `secret.list` replies for the mark; the synced
//! values and their computers are made up for the pictures.
//! Every row is read through the live decoders. No scene installs a route,
//! and the window only looks.

use alfonso_core::sign_ins::uses::{self, Listing};
use alfonso_core::wire::computers::{Candidate, Candidates};
use serde_json::{Value, json};

use super::outside::hold_overview;
use super::{Preview, State, TITLE, inventory};
use crate::panes::sign_ins::this_computer_only;
use crate::state::App;

/// The kept key, the synced key and the plain key, by the vault's ids.
const KEPT: &str = "apikey:openai:desk-local";
const PLAIN: &str = "apikey:openai:desk-plain";
const SYNCED: &str = "apikey:sync-listing";

/// The person's other computers, by the fingerprints the vault names them
/// with.
const LAPTOP: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TRAVEL: &str = "cccccccccccccccccccccccccccccccc";

/// Which state of the keys a picture shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    List,
    /// The synced key open, the keyboard on its Keep only on this computer.
    Keep,
    /// The question before keeping the synced key here.
    Confirm,
    /// The kept key open, the keyboard on its Share with your other computers.
    Share,
    /// The synced key after the vault refused: its copies changed since the
    /// list was read.
    Refused,
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("this-computer-only-list", |s| keys(s, Look::List)),
    ("this-computer-only-keep", |s| keys(s, Look::Keep)),
    ("this-computer-only-confirm", |s| keys(s, Look::Confirm)),
    ("this-computer-only-share", |s| keys(s, Look::Share)),
    ("this-computer-only-secrets", secrets),
    ("this-computer-only-refused", |s| keys(s, Look::Refused)),
];

/// The person's computers as the paired-computer list names them.
fn computers(s: &mut App) {
    let device = |fingerprint: &str, name: &str| Candidate {
        fingerprint: fingerprint.into(),
        name: name.into(),
        platform: "macos".into(),
        state: "paired".into(),
        online: None,
        last_seen_ms: None,
    };
    s.data.computers.read = Some(Ok(Candidates {
        registry: "synced".into(),
        devices: vec![device(LAPTOP, "Laptop"), device(TRAVEL, "Travel")],
        automatic_shares: None,
    }));
}

/// The values behind a synced name: one made on Laptop, one on Travel.
fn synced(item: &str, second: &str) -> Value {
    json!({"items": [
        {"item_id": item, "version": 1, "owner": LAPTOP, "created_at_ms": 1_700_000_000_000_i64},
        {"item_id": second, "version": 1, "owner": TRAVEL, "created_at_ms": 1_700_000_000_000_i64},
    ]})
}

/// A key in the shape the recorded `connectors.list` reply lists it.
fn key(id: &str, name: &str, label: Option<&str>, incarnation: &str, openai: bool) -> Value {
    let mut row = json!({
        "added_at_ms": 1_700_000_000_000_i64, "groups": [], "id": id,
        "incarnation": incarnation, "kind": "api_key", "name": name, "permissions": [],
        "setup": [{"state": "done", "step": "key", "where": "computer"}],
        "status": {"state": "ok"},
    });
    if openai {
        row["category"] = json!("ai_models");
        row["fusiform_provider_id"] = json!("openai");
        row["groups"] = json!(["llm-provider", "media-provider"]);
    }
    if let Some(label) = label {
        row["label"] = json!(label);
    }
    row
}

fn key_rows() -> Vec<Value> {
    let mut kept = key(
        KEPT,
        "OpenAI",
        Some("desk-local"),
        "000000000000000000000000000000a1",
        true,
    );
    kept["this_computer_only"] = json!(true);
    let plain = key(
        PLAIN,
        "OpenAI",
        Some("desk-plain"),
        "000000000000000000000000000000a2",
        true,
    );
    let mut synced_key = key(
        SYNCED,
        SYNCED,
        None,
        "000000000000000000000000000000a0",
        false,
    );
    synced_key["sync"] = synced(
        "11111111111111111111111111111111",
        "22222222222222222222222222222222",
    );
    vec![kept, plain, synced_key]
}

/// The vault's recorded reply to keeping a synced key here whose copies
/// aren't the listed ones any more.
fn stale_reply() -> Vec<u8> {
    let samples: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/this-computer-only-desktop-v1/this-computer-only-desktop.json"
    ))
    .expect("the recorded samples read");
    serde_json::to_vec(&samples["cases"]["key.stale_items"]["reply"]).expect("a reply encodes")
}

fn keys(s: &mut App, look: Look) {
    s.windows.scene_mut().gate.look_only();
    let place = s
        .views()
        .iter()
        .find(|view| view.template_name() == TITLE)
        .expect("Sign-ins & keys is a place")
        .id
        .clone();
    s.show_view(&place);
    computers(s);
    hold_overview(s, |body| {
        body["connections"] = json!([]);
        body["bots"] = json!([]);
    });
    let mut vault = inventory(key_rows(), false);
    if look == Look::Refused {
        // The vault's recorded answer to keeping the synced key here, worded
        // under its row as the answer to a press would be. Nothing is
        // pressed or sent.
        assert!(vault.picture_marking_answer(SYNCED, &stale_reply()));
    }
    let opened = match look {
        Look::Keep | Look::Confirm => Some(SYNCED),
        Look::Share => Some(KEPT),
        Look::List | Look::Refused => None,
    };
    let listing = opened.map(|id| {
        assert!(vault.open_row(id));
        let row = vault
            .rows()
            .and_then(|rows| rows.iter().find(|row| row.id == id))
            .expect("the scene lists the key");
        Listing::new(uses::sections(row)[0], id)
    });
    let picture_focus = listing.clone().filter(|_| look != Look::Confirm);
    *s.panes.sign_ins = State {
        vault,
        preview: Some(Preview::Rest),
        opened_in: listing.clone(),
        picked: listing.clone(),
        picture_focus,
        ..State::default()
    };
    // What the vault's settings said: keys and secrets sync.
    crate::panes::sign_ins::sync_setting::picture(s, Some(true));
    if look == Look::Confirm
        && let Some(listing) = listing
    {
        let vault = &s.panes.sign_ins.vault;
        let row = vault
            .rows()
            .and_then(|rows| rows.iter().find(|row| row.id == SYNCED))
            .cloned()
            .expect("the scene lists the synced key");
        let key = vault
            .row_key(SYNCED)
            .expect("the scene lists the synced key");
        let send: this_computer_only::Send =
            std::rc::Rc::new(move |s: &mut App, control: &str, tx: &mut rune::Tx| {
                crate::panes::sign_ins::actions::mark(s, &listing, &key, true, control, tx);
            });
        this_computer_only::ask(s, crate::state::SCENE, &row.name, send);
    }
}

/// The Secrets page with `desk-local` kept on this computer alone and open,
/// beside a plain secret and a synced one.
fn secrets(s: &mut App) {
    let secret = |name: &str, incarnation: &str| {
        json!({
            "flow_grants": [], "grants": [], "host": "x.test", "incarnation": incarnation,
            "kind": "agent_api_key", "location": "authorization_bearer", "name": name,
            "state": "active",
        })
    };
    let mut kept = secret("desk-local", "000000000000000000000000000000b0");
    kept["this_computer_only"] = json!(true);
    let plain = secret("desk-plain", "000000000000000000000000000000b2");
    let mut synced_secret = secret("sync-listing-secret", "000000000000000000000000000000b3");
    synced_secret["path_prefix"] = json!("/demo");
    synced_secret["sync"] = synced(
        "33333333333333333333333333333333",
        "44444444444444444444444444444444",
    );
    let list = json!({"result": {"secrets": [kept, plain, synced_secret]}});
    crate::panes::sign_ins::secrets::show_marked(s, &list, "desk-local");
    computers(s);
    crate::panes::sign_ins::sync_setting::picture(s, Some(true));
}
