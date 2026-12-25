//! Pictures of choosing which value of a key or secret to keep, when the
//! person's computers saved different values under its name: DeepSeek's
//! key for models and search with a value from Laptop and one from Studio,
//! the dialog with nothing chosen, with Studio chosen, after a third value
//! arrived, and with both values from Studio; the same with a long label
//! and long computer names; and the secret github, listed and with Studio
//! chosen.
//! Every row here is made up for the picture and read through the live
//! decoders. No scene installs a route, and the window only looks.

use alfonso_core::sign_ins::state::{Effect, InventoryWatch, State as Vault};
use alfonso_core::wire::computers::{Candidate, Candidates};
use alfonso_core::wire::sync::Item;
use chrono::{Datelike, TimeZone};
use serde_json::{Value, json};

use super::shared::{self, DEEPSEEK};
use super::{inventory_and_watch, providers};
use crate::panes::sign_ins::versions::{self, Book};
use crate::state::App;

/// The person's computers, by the fingerprints the vault names them with.
const LAPTOP: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const STUDIO: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const OFFICE: &str = "dddddddddddddddddddddddddddddddd";

/// The values, by item id.
const FIRST: &str = "11111111111111111111111111111111";
const SECOND: &str = "22222222222222222222222222222222";
const THIRD: &str = "55555555555555555555555555555555";

/// Which state a picture shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::panes::sign_ins) enum Look {
    List,
    Choose,
    Picked,
    Changed,
    TwoFromStudio,
    /// Studio chosen, with a long label on the key and long computer names.
    LongWords,
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("key-versions-list", |s| keys(s, Look::List)),
    ("key-versions-choose", |s| keys(s, Look::Choose)),
    ("key-versions-picked", |s| keys(s, Look::Picked)),
    ("key-versions-changed", |s| keys(s, Look::Changed)),
    ("key-versions-two-from-studio", |s| {
        keys(s, Look::TwoFromStudio)
    }),
    ("key-versions-long-words", |s| keys(s, Look::LongWords)),
    ("secret-versions-list", |s| secrets(s, false)),
    ("secret-versions-picked", |s| secrets(s, true)),
    ("secret-delete-different-versions", |s| {
        secrets(s, false);
        super::super::secrets::refused_in_scene(s, "github", "sync_conflict_unresolved");
        assert!(s.panes.sign_ins.secrets.book.open_versions("github"));
        versions::open_in_scene(s, Book::Secrets);
    }),
];

/// A word too long for any line it stands in.
const LONG: &str = "ExtremelyLongUnbrokenNameToCheckThatEveryLineStillHasRoom";

/// The person's computers as Callosum lists them.
fn computers(s: &mut App, long: bool) {
    let name = |name: &str| {
        if long {
            format!("{name}{LONG}")
        } else {
            name.to_owned()
        }
    };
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
        devices: vec![
            device(LAPTOP, &name("Laptop")),
            device(STUDIO, &name("Studio")),
            device(OFFICE, &name("Office")),
        ],
        automatic_shares: None,
    }));
}

/// `day` December of the scene's year at `hour`:`minute`, on this
/// computer's calendar.
fn at(s: &App, day: u32, hour: u32, minute: u32) -> i64 {
    let zone = s.zone();
    let year = zone.at(s.fleet_model().now).map_or(2026, |now| now.year());
    zone.with_ymd_and_hms(year, 12, day, hour, minute, 0)
        .single()
        .map_or(0, |at| at.timestamp_millis())
}

/// The values listed: Laptop's, which this computer uses, and Studio's;
/// Office's too once it arrived. With both from Studio, the first is
/// Studio's as well.
fn candidates(s: &App, look: Look, third: bool) -> Value {
    let first_owner = if look == Look::TwoFromStudio {
        STUDIO
    } else {
        LAPTOP
    };
    let mut candidates = vec![
        json!({"item_id": FIRST, "version": 1, "owner": first_owner,
            "created_at_ms": at(s, 14, 10, 42), "in_use": true}),
        json!({"item_id": SECOND, "version": 1, "owner": STUDIO,
            "created_at_ms": at(s, 16, 17, 6)}),
    ];
    if third {
        candidates.push(json!({"item_id": THIRD, "version": 1, "owner": OFFICE,
            "created_at_ms": at(s, 17, 8, 28)}));
    }
    json!({"candidates": candidates})
}

fn key_rows(s: &App, look: Look, third: bool) -> Vec<Value> {
    let mut rows = shared::rows(s.fleet_model().now);
    for row in &mut rows {
        if row["id"] == DEEPSEEK {
            row["sync_conflict"] = candidates(s, look, third);
            if look == Look::LongWords {
                row["label"] = json!(format!("work{LONG}"));
            }
        }
    }
    rows
}

/// The vault's list again after its watch said it changed.
fn relist(vault: &mut Vault, watch: InventoryWatch, rows: Vec<Value>) {
    let body = br#"{"kind":"changed","epoch":"scene","seq":2,"version":"2"}"#;
    let Some(Effect::Read(read)) = vault.inventory_notice(watch, body) else {
        unreachable!("a change notice reads the list again");
    };
    let reply = serde_json::to_vec(&json!({"result": {"rows": rows}})).unwrap();
    vault.read_reply(&read, Ok(&reply));
}

fn keys(s: &mut App, look: Look) {
    shared::show(s, shared::Look::Closed);
    computers(s, look == Look::LongWords);
    let (mut vault, watch) = inventory_and_watch(key_rows(s, look, false), false, providers());
    if look != Look::List {
        assert!(vault.open_versions(DEEPSEEK));
        let names = versions::computer_names(s);
        let names = |owner: &str| names.get(owner).cloned();
        let pick = |vault: &mut Vault, id: &str| {
            let item = Item {
                item_id: id.into(),
                version: 1,
            };
            assert!(vault.pick_version(&item, &names, s.zone()));
        };
        match look {
            Look::Picked | Look::TwoFromStudio | Look::LongWords => pick(&mut vault, SECOND),
            Look::Changed => {
                // Studio was chosen, then Office's value arrived.
                pick(&mut vault, SECOND);
                relist(&mut vault, watch, key_rows(s, look, true));
            }
            Look::List | Look::Choose => {}
        }
    }
    s.panes.sign_ins.vault = vault;
    if look != Look::List {
        versions::open_in_scene(s, Book::Keys);
    }
}

fn secrets(s: &mut App, picked: bool) {
    let conflict = candidates(s, Look::Picked, false);
    super::super::secrets::show_with_conflict(s, "github", conflict);
    computers(s, false);
    if !picked {
        return;
    }
    assert!(s.panes.sign_ins.secrets.book.open_versions("github"));
    let names = versions::computer_names(s);
    let zone = s.zone();
    let item = Item {
        item_id: SECOND.into(),
        version: 1,
    };
    assert!(s.panes.sign_ins.secrets.book.pick_version(
        &item,
        &|owner| names.get(owner).cloned(),
        zone
    ));
    versions::open_in_scene(s, Book::Secrets);
}
