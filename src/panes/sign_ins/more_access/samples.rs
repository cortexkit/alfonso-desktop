//! A card's sign-in at each of its steps, for the pictures and the window
//! tests. The sign-in runs in core through a gate of its own, answered in the
//! shapes the vault's recorded replies have; every request it builds is
//! dropped.

use std::time::Duration;

use alfonso_core::gate::{Gate, Press};
use alfonso_core::sign_ins::state::{Input, State as Vault};
use serde_json::{Value, json};

use super::super::scenes::{self, inventory};
use super::*;

/// The saved sign-in that Cloudflare's card names.
pub(crate) const CLOUDFLARE: &str = "oauth:mcp:mcp.cloudflare.com-08594bff";

/// How far a picture's sign-in has come.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Look {
    Rest,
    Waiting,
    Checking,
    StillChecking,
    Cancelled,
    OtherAccount,
}

/// The vault's list: Cloudflare's sign-in. Google Workspace's isn't in it,
/// as in a list read before it was saved, so its card is named by its title.
pub(crate) fn rows() -> Vec<Value> {
    vec![scenes::connector(
        CLOUDFLARE,
        "Cloudflare",
        "connections",
        "ok",
        None,
        false,
    )]
}

fn bytes(reply: &Value) -> Vec<u8> {
    serde_json::to_vec(reply).expect("a reply encodes")
}

/// Starts `card`'s sign-in in `vault` as a press would, and answers it with
/// the page to sign in on and then with `event`, if any.
fn run(vault: &mut Vault, card: &Card, event: Option<&Value>) {
    let sign_in = card.sign_in.as_deref().expect("the card has its button");
    let name = rules::service(card, None).expect("the title names the service");
    let began = std::time::Instant::now();
    let mut gate = Gate::default();
    gate.set_active(0, true, began);
    let input = Input {
        gate: &mut gate,
        press: Press::Direct,
        now: began + Duration::from_secs(5),
    };
    let Some(Effect::Write { id, .. }) = vault.start_for_card(&card.id, &name, sign_in, input)
    else {
        panic!("the sample sign-in starts");
    };
    let reply = json!({"result": {"session": "sample", "mode": "loopback",
        "url": "https://sign-in.example/authorize"}});
    let watch = vault
        .start_reply(id, Ok(&bytes(&reply)))
        .into_iter()
        .find_map(|effect| match effect {
            Effect::WatchSession(watch) => Some(watch),
            _ => None,
        })
        .expect("the sample sign-in is watched");
    if let Some(event) = event {
        vault.session_reply(&watch, Ok(&bytes(event)));
    }
}

/// Puts [`rows`] in the vault's list, and the sign-in of the
/// listed card `id` where `look` says.
pub(crate) fn picture(s: &mut App, id: &str, look: Look) {
    let card = s.data.approvals.cards[id].clone();
    let id = card.sign_in.as_deref().map(|sign_in| sign_in.id.clone());
    let saved = json!({"result": {"event": "done", "id": id,
        "identity": {"account_id": null, "email": "person@example.com", "org_name": null},
        "notes": []}});
    let failed = |reason: &str| json!({"result": {"event": "failed", "reason": reason}});
    let event = match look {
        Look::Rest | Look::Waiting => None,
        Look::Checking | Look::StillChecking => Some(saved),
        Look::Cancelled => Some(failed("cancelled")),
        Look::OtherAccount => Some(failed("account_changed")),
    };
    let now = crate::gate::now(s);
    let state = &mut *s.panes.sign_ins;
    state.vault = inventory(rows(), false);
    if look == Look::Rest {
        return;
    }
    run(&mut state.vault, &card, event.as_ref());
    if let Some((_, how)) = state.vault.take_card_ending() {
        let cards = &s.data.approvals.cards;
        state.more_access.endings.keep(&card, how, now);
        if look == Look::StillChecking {
            state
                .more_access
                .endings
                .settle(cards, now + rules::CHECK_FOR);
        }
    }
}
