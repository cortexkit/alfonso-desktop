//! Pictures of a sign-in that goes on, or ended, while the person looks at
//! something else, and what holds the vault's one sign-in in the tests of the
//! places that wait for it. Each runs in core through a gate of its own;
//! every request it builds is dropped.

use alfonso_core::connect::Need;
use alfonso_core::gate::{Gate, Press};
use alfonso_core::sign_ins::rows::RowAction;
use alfonso_core::sign_ins::state::{ConnectMethod, Effect, Input, SessionWatch, State as Vault};
use serde_json::json;

use super::{Preview, show};
use crate::state::App;

fn press(gate: &mut Gate, now: std::time::Instant) -> Input<'_> {
    Input {
        gate,
        press: Press::Direct,
        now,
    }
}

/// Runs the sign-in `start` begins in `vault` to where the person finishes it
/// in the browser.
fn begin(
    vault: &mut Vault,
    start: impl FnOnce(&mut Vault, Input<'_>) -> Option<Effect>,
) -> SessionWatch {
    let began = std::time::Instant::now();
    let mut gate = Gate::default();
    gate.set_active(0, true, began);
    let now = began + std::time::Duration::from_secs(5);
    let Some(Effect::Write { id, .. }) = start(vault, press(&mut gate, now)) else {
        panic!("the sample sign-in starts");
    };
    let reply = json!({
        "session": "sample", "mode": "loopback", "url": "https://sign-in.example/",
    });
    let watch = vault
        .start_reply(id, Ok(reply.to_string().as_bytes()))
        .into_iter()
        .find_map(|effect| match effect {
            Effect::WatchSession(watch) => Some(watch),
            _ => None,
        })
        .expect("the sample sign-in is watched");
    assert!(vault.press_page(id, press(&mut gate, now)).is_some());
    watch
}

/// The vault stopped waiting for the sign-in `watch` follows.
pub(crate) fn expires(s: &mut App, watch: &SessionWatch) {
    let ended = json!({"event": "failed", "reason": "expired"}).to_string();
    s.panes
        .sign_ins
        .vault
        .session_reply(watch, Ok(ended.as_bytes()));
}

/// A sign-in to Linear begun elsewhere is open.
pub(crate) fn another(s: &mut App) -> SessionWatch {
    let need = Need {
        provider: "linear".into(),
        connect_ref: "begun-elsewhere".into(),
        resource: None,
    };
    begin(&mut s.panes.sign_ins.vault, |vault, input| {
        vault.start_connect(&need, "Linear", ConnectMethod::SignIn, input)
    })
}

/// The sign-in of the listed row `id` is made again.
#[cfg(test)]
pub(crate) fn of_row(s: &mut App, id: &str) -> SessionWatch {
    let vault = &mut s.panes.sign_ins.vault;
    let key = vault.row_key(id).expect("the row is listed");
    begin(vault, |vault, input| vault.start_row_from_afar(&key, input))
}

/// ChatGPT's row, as the person finds it when its sign-in ran out of time
/// while they looked at another page.
pub(super) fn failed(s: &mut App) {
    show(s, Preview::Rest);
    let vault = &mut s.panes.sign_ins.vault;
    let key = vault.row_key("chatgpt").expect("ChatGPT is listed");
    let watch = begin(vault, |vault, input| {
        vault.start_row(&key, RowAction::SignInAgain, input)
    });
    vault.step_away();
    expires(s, &watch);
}

/// A sign-in begun with Add, whose dialog the person closed while they finish
/// it in the browser.
pub(super) fn added(s: &mut App) {
    show(s, Preview::Rest);
    let vault = &mut s.panes.sign_ins.vault;
    let entry = vault
        .add_entries("")
        .find(|entry| entry.mode == alfonso_core::wire::login::ProviderMode::Browser)
        .expect("the sample catalog has a browser sign-in")
        .id
        .clone();
    begin(vault, |vault, input| {
        vault.start_add(&entry, false, "", false, input)
    });
}
