//! Pictures of Budgets' block that names the API keys no limit counts, over
//! the page's home scene: with none, with the Spending Tracker's recorded one
//! and two keys (`fixtures/budget-unknown-payer-v1`), with more than it
//! names, with keys whose cost can't be set here, with long names, and with
//! the cost dialog open. The vault's keys are made up.

use alfonso_core::wire::computers::{Candidate, Candidates};
use alfonso_core::wire::spend_limits::{Listed, Sent, UnknownPayer, status_reply};

use super::budgets_scenes::{self, LONG, State};
use crate::panes::sign_ins::cost_edit;
use crate::panes::sign_ins::scenes::{UncountedKey, hold_keys};
use crate::shown::Shown;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("budgets-uncounted-none", |s| stage(s, Keys::None)),
    ("budgets-uncounted-one", |s| stage(s, Keys::One)),
    ("budgets-uncounted-two", |s| stage(s, Keys::Two)),
    ("budgets-uncounted-seven", |s| stage(s, Keys::Seven)),
    ("budgets-uncounted-elsewhere", |s| stage(s, Keys::Elsewhere)),
    ("budgets-uncounted-long", |s| stage(s, Keys::Long)),
    ("budgets-uncounted-dialog", |s| {
        stage(s, Keys::One);
        cost_edit::open_in_scene(s, NANO);
    }),
];

/// Which keys a picture shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Keys {
    None,
    One,
    Two,
    /// More than the block names.
    Seven,
    /// Kept on a computer with a name, on one without, and not listed.
    Elsewhere,
    /// Names longer than any line, one of them on another computer.
    Long,
}

/// The recorded keys' ids.
pub(super) const NANO: &str = "apikey:nano-gpt";
pub(super) const WORK: &str = "apikey:my-provider:work";

/// The fingerprint of the computer the pictures name.
const WORKSHOP: &str = "1a2b3c4d5e6f708192a3b4c5d6e7f801";
const LONG_COMPUTER: &str = "5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b";
const NAMELESS: &str = "9c0d1e2f3a4b5c6d7e8f9a0b1c2d3e4f";

const fn key(id: &'static str, name: &'static str) -> UncountedKey {
    UncountedKey {
        id,
        name,
        label: None,
        home: None,
    }
}

/// The member of a recorded reply.
fn recorded(exchange: &[u8]) -> Sent<Listed<UnknownPayer>> {
    let exchange: serde_json::Value = serde_json::from_slice(exchange).expect("a pinned exchange");
    let reply = serde_json::to_vec(&exchange["reply"]).expect("a reply");
    status_reply(&reply)
        .expect("the status reads")
        .0
        .unknown_payer
}

fn made_up(keys: &[(&str, u64)]) -> Sent<Listed<UnknownPayer>> {
    Sent::Read(Listed {
        items: keys
            .iter()
            .map(|&(id, calls_this_month)| UnknownPayer {
                credential_id: id.into(),
                calls_this_month,
            })
            .collect(),
        dropped: 0,
    })
}

/// Budgets' home scene with `keys` counted by no limit.
pub(super) fn stage(s: &mut App, keys: Keys) {
    budgets_scenes::approved(s, State::Home);
    let nano = key(NANO, "NanoGPT");
    let work = UncountedKey {
        label: Some("work"),
        ..key(WORK, "My Provider")
    };
    let kept = |id, name, home| UncountedKey {
        home: Some(home),
        ..key(id, name)
    };
    let (vault, member) = match keys {
        Keys::None => (
            vec![nano, work],
            recorded(include_bytes!(
                "../../../fixtures/budget-unknown-payer-v1/none.json"
            )),
        ),
        Keys::One => (
            vec![nano, work],
            recorded(include_bytes!(
                "../../../fixtures/budget-unknown-payer-v1/one-key.json"
            )),
        ),
        Keys::Two => (
            vec![nano, work],
            recorded(include_bytes!(
                "../../../fixtures/budget-unknown-payer-v1/two-keys.json"
            )),
        ),
        Keys::Seven => (
            vec![nano, work, key("apikey:groq", "Groq")],
            made_up(&[
                ("apikey:groq", 1204),
                (NANO, 12),
                (WORK, 3),
                ("apikey:mistral", 3),
                ("apikey:together", 2),
                ("apikey:fireworks", 1),
                ("apikey:cerebras", 1),
            ]),
        ),
        Keys::Elsewhere => (
            vec![
                kept(NANO, "NanoGPT", WORKSHOP),
                kept("apikey:groq", "Groq", NAMELESS),
            ],
            made_up(&[(NANO, 12), ("apikey:groq", 3), (WORK, 1)]),
        ),
        Keys::Long => (
            vec![
                key(NANO, LONG),
                UncountedKey {
                    label: Some(LONG),
                    ..kept(WORK, LONG, LONG_COMPUTER)
                },
            ],
            made_up(&[(NANO, 1204), (WORK, 1)]),
        ),
    };
    hold_keys(s, &vault);
    let computer = |fingerprint: &str, name: &str| Candidate {
        fingerprint: fingerprint.into(),
        name: name.into(),
        platform: "linux".into(),
        state: "paired".into(),
        online: None,
        last_seen_ms: None,
    };
    s.data.computers.apply_read(Ok((
        Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices: vec![
                computer(WORKSHOP, "Workshop Desk"),
                computer(LONG_COMPUTER, LONG),
            ],
        },
        Vec::new(),
    )));
    if let Some(Ok(read)) = &mut Shown::quiet(&mut s.data.spending).read {
        read.status.unknown_payer = member;
    }
}
