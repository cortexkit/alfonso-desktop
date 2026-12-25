//! What the media tests read: the Spending Tracker's published settings
//! declaration with the media list (`settings-declaration-v2`), its
//! published media samples, and accepted settings built around them. Each
//! published file is checked against its set's manifest, and the manifest
//! against the digest its `PROVENANCE.md` gives, before it is used; the
//! files themselves are never changed.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::panes::settings::state::SettingsState;
use crate::panes::spending::{Named, settings};
use crate::wire::settings::{Schema, ShowPair, decode_schema, decode_show};
use crate::wire::spend_limits::{
    CheckParams, MediaCheck, MediaRule, Sent, Status, media_check_reply, status_reply,
};

use super::Roster;

/// A tagged set of published files and the SHA-256 of its `SHA256SUMS`.
pub type Set = (&'static str, &'static str);

/// The earlier settings declaration with the media list and no shared fields.
pub(crate) const DECLARATION: Set = (
    "settings-declaration-v2",
    "4ec6c9ec9be3953c222120844eacc621e0fbbcec768800354b11244fb3e3dd62",
);
/// Shared periods, whole named lists and the reset time zone, as published.
pub(crate) const SHARED: Set = (
    "settings-declaration-v4",
    "c7058dac6b0d4410687eb4364b6196b4227b866b466463c3ada06970965290c1",
);
/// The media samples that report each one-off amount's start.
pub(crate) const WITH_START: Set = (
    "budget-media-v1.5",
    "02c57ce0bd9d9eb784c39397ac386887b35f4fa31237a7d1cd932a7546031c35",
);
/// The earlier media samples, which leave the start out.
pub(crate) const WITHOUT_START: Set = (
    "budget-media-v1.2",
    "b5fe3ef2a8f0a228afc7abb7b5f2c804bf1c390a06bf8ba028427f96a9b3e837",
);

fn file(set: &str, name: &str) -> Vec<u8> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    std::fs::read(dir.join(set).join(name)).unwrap_or_else(|_| panic!("{set}/{name}"))
}

/// One published file's bytes, once its set's manifest matches the pinned
/// digest and the file matches its line in the manifest.
pub fn published((set, sum): Set, name: &str) -> Vec<u8> {
    let manifest = String::from_utf8(file(set, "SHA256SUMS")).unwrap();
    assert_eq!(hex::encode(Sha256::digest(&manifest)), sum, "{set}");
    let provenance = String::from_utf8(file(set, "PROVENANCE.md")).unwrap();
    assert!(
        provenance.contains(sum),
        "{set}'s provenance names its manifest"
    );
    let digest = manifest
        .lines()
        .find_map(|line| {
            let (digest, listed) = line.split_once("  ")?;
            (listed == name).then_some(digest)
        })
        .unwrap_or_else(|| panic!("{set}/{name} is not in its manifest"));
    let bytes = file(set, name);
    assert_eq!(hex::encode(Sha256::digest(&bytes)), digest, "{set}/{name}");
    bytes
}

/// A published JSON file, parsed.
pub fn json_of(set: Set, name: &str) -> Value {
    serde_json::from_slice(&published(set, name)).unwrap()
}

/// The declaration's schema as the daemon serves it.
pub fn declared() -> Value {
    json_of(DECLARATION, "schema.json")
}

/// `schema` as the daemon's `config.schema` reply carries it.
pub fn schema_of(schema: Value, digest: &str) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": settings::MODULE, "schema_digest": digest, "schema": schema
        }))
        .unwrap(),
    )
    .unwrap()
}

/// The published declaration, decoded.
pub(crate) fn tagged_schema() -> Schema {
    schema_of(declared(), "sha256:settings-declaration-v2")
}

/// The user level's settings as read at `generation`: `user` alone, over
/// no defaults.
pub fn pair(generation: u64, user: &Value) -> ShowPair {
    let show = |effective: &Value, layers: Value| {
        decode_show(
            &serde_json::to_vec(&json!({
                "module_id": settings::MODULE, "base_generation": generation,
                "effective": effective, "sources": {}, "layers": layers, "stamped": true
            }))
            .unwrap(),
        )
        .unwrap()
    };
    let default_layer = json!({"layer": "default", "document": {}});
    ShowPair {
        shown: show(
            user,
            json!([default_layer, {"layer": "user", "document": user}]),
        ),
        above: show(&json!({}), json!([default_layer])),
    }
}

/// Settings with the published schema and `user` saved, read at
/// generation 1.
pub fn state(user: Value) -> SettingsState {
    state_with(tagged_schema(), user)
}

pub(crate) fn state_with(schema: Schema, user: Value) -> SettingsState {
    let mut state = SettingsState::default();
    crate::panes::settings::state::take_schema(&mut state, settings::MODULE.into(), Ok(schema));
    assert!(state.accept_shows(settings::key(), pair(1, &user)));
    state
}

/// The saved settings change, as a newer read at `generation` says.
pub(crate) fn resave(state: &mut SettingsState, generation: u64, user: Value) {
    assert!(state.accept_shows(settings::key(), pair(generation, &user)));
}

/// The published settings' media list.
pub(crate) fn published_rules(set: Set) -> Value {
    json_of(set, "settings.json")["spend_limits"]["media"].clone()
}

/// User settings holding `media` at the media list, beside an overall
/// monthly limit.
pub(crate) fn with_media(media: Option<Value>) -> Value {
    let mut user = json!({"spend_limits": {"overall": {"month_usd": 100}}});
    if let Some(media) = media {
        user["spend_limits"]["media"] = media;
    }
    user
}

/// A published status reply, decoded as the daemon wraps it.
pub fn status(set: Set, name: &str) -> Status {
    let body = json_of(set, name);
    let (status, _) =
        status_reply(&serde_json::to_vec(&json!({ "result": body })).unwrap()).unwrap();
    status
}

/// The media rules a published status reports.
pub fn status_rules(set: Set, name: &str) -> Vec<MediaRule> {
    match status(set, name).media {
        Sent::Read(listed) => listed.items,
        _ => panic!("{name} reports its media rules"),
    }
}

/// A published media check for the published agent and project, wrapped
/// as the daemon sends a module's reply.
pub fn check(set: Set, name: &str) -> MediaCheck {
    check_body(json_of(set, name))
}

/// A media check reply's body for the published agent and project, read
/// as the daemon wraps it.
pub(crate) fn check_body(body: Value) -> MediaCheck {
    let asked = CheckParams::new("example-agent", Some("example-project")).unwrap();
    media_check_reply(
        &serde_json::to_vec(&json!({ "result": body })).unwrap(),
        &asked,
    )
    .unwrap()
    .0
}

pub fn named(id: &str, name: &str) -> Named {
    Named {
        id: id.into(),
        name: name.into(),
        about: None,
        provider: None,
    }
}

/// The published samples' Alfonso, project and workspace, named.
pub struct People {
    pub agents: Vec<Named>,
    pub projects: Vec<Named>,
    pub workspaces: Vec<Named>,
}

impl People {
    pub fn sample() -> Self {
        Self {
            agents: vec![
                named("example-agent", "CMO"),
                named("other-agent", "Writer"),
            ],
            projects: vec![named("example-project", "Launch")],
            workspaces: vec![named("example-workspace", "Marketing")],
        }
    }

    pub fn roster(&self) -> Roster<'_> {
        Roster {
            agents: &self.agents,
            projects: &self.projects,
            workspaces: &self.workspaces,
            sign_ins: &[],
        }
    }
}
