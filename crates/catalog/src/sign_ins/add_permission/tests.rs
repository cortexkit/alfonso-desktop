//! What the part says after its sign-in, by what the vault and Service
//! Connections say then. The vault's `scopes` on a listed sign-in has no
//! recorded reply yet; the shape here is the one its next version is to send.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::*;
use crate::gate::{Gate, Press};
use crate::panes::catalog::review::rescope::tests::{saved, vault};
use crate::sign_ins::state::{Effect, Input};

const ACCOUNT: &str = "oauth:google-workspace";

fn scope(scope: &str, label: Option<&str>) -> Scope {
    Scope {
        scope: scope.into(),
        label: label.map(str::to_owned),
    }
}

fn ask(vault: &Vault, missing: bool) -> Ask {
    Ask {
        need: Need {
            provider: "google-workspace".into(),
            connect_ref: "a place".into(),
            resource: None,
        },
        at: At::Google,
        scopes: vec![
            scope("mail.modify", Some("Read and change your email")),
            scope("mail.settings", None),
        ],
        accounts: rescope::accounts(vault, "google-workspace").unwrap(),
        picks: false,
        missing,
    }
}

fn row(scopes: Option<&[&str]>) -> Value {
    let mut row = saved(ACCOUNT, "google-workspace", Some("ada@example.com"), None);
    if let Some(scopes) = scopes {
        row["scopes"] = json!(scopes);
    }
    row
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// Presses the part's button and runs its sign-in to the vault's word
/// `event`. Gives the read of the vault's list that follows, if any.
fn sign_in(vault: &mut Vault, ask: &Ask, event: &Value) -> Option<Effect> {
    let began = Instant::now();
    let mut gate = Gate::default();
    gate.set_active(0, true, began);
    let input = Input {
        gate: &mut gate,
        press: Press::Direct,
        now: began + Duration::from_secs(5),
    };
    let account = &ask.accounts[0].id;
    let started =
        vault.start_add_permission(&ask.need, ask.at.name(), account, ask.scopes.clone(), input);
    let Some(Effect::Write { id, .. }) = started else {
        panic!("the sign-in starts");
    };
    assert_eq!(
        phase(ask, vault),
        Phase::Running(connect::SIGNING.to_owned())
    );
    let session = json!({"result": {"session": "s", "mode": "loopback",
                                    "url": "https://accounts.example/"}});
    let watch = vault
        .start_reply(id, Ok(&bytes(&session)))
        .into_iter()
        .find_map(|effect| match effect {
            Effect::WatchSession(watch) => Some(watch),
            _ => None,
        })
        .expect("the sign-in is watched");
    vault.session_reply(&watch, Ok(&bytes(event)))
}

fn done() -> Value {
    json!({"event": "done", "id": ACCOUNT, "identity": {"email": "ada@example.com"}, "notes": []})
}

fn relist(vault: &mut Vault, read: Option<Effect>, row: Value) {
    let Some(Effect::Read(read)) = read else {
        panic!("the vault's list is read again");
    };
    vault.read_reply(&read, Ok(&bytes(&json!({"result": {"rows": [row]}}))));
}

/// Only the vault's own list proves that a permission is there, and only a
/// list read after the sign-in proves that one is missing.
#[test]
fn added_is_said_only_once_the_vault_lists_every_permission() {
    let had = &["mail.modify"][..];
    let all = &["mail.modify", "mail.settings", "openid"][..];
    let mut vault = vault(vec![row(Some(had))]);
    let ask = ask(&vault, false);
    let read = sign_in(&mut vault, &ask, &done());
    let again = Phase::SignedIn("Signed in to Google again");
    assert_eq!(phase(&ask, &vault), again, "the list is from before");
    assert!(!again.offers(&ask) && again.is_done());
    relist(&mut vault, read, row(Some(all)));
    let added = phase(&ask, &vault);
    assert_eq!(
        added.line(),
        Some("The new permissions were added to ada@example.com.")
    );
    assert!(matches!(added, Phase::Added(_)) && !added.offers(&ask) && added.is_done());
}

/// A vault that doesn't list permissions leaves it at the sign-in. Where
/// Service Connections still says they are missing, they are offered again.
#[test]
fn a_vault_that_lists_no_permissions_never_leads_to_added() {
    for missing in [false, true] {
        let mut vault = vault(vec![row(None)]);
        let ask = ask(&vault, missing);
        let read = sign_in(&mut vault, &ask, &done());
        relist(&mut vault, read, row(None));
        let phase = phase(&ask, &vault);
        assert_eq!(phase.line(), Some("Signed in to Google again"));
        assert_eq!(phase.offers(&ask), missing);
    }
}

/// What is still missing is named in the review's words, or by its exact
/// name without any, and offered again.
#[test]
fn a_permission_still_missing_is_named_and_offered_again() {
    let mut listed = vault(vec![row(None)]);
    let asked = ask(&listed, false);
    let read = sign_in(&mut listed, &asked, &done());
    relist(&mut listed, read, row(Some(&["mail.settings"])));
    let still = phase(&asked, &listed);
    assert_eq!(
        still.line(),
        Some("Still missing: Read and change your email.")
    );
    assert!(still.offers(&asked) && !still.is_done());

    // Service Connections names fewer than were asked for.
    let mut unlisted = vault(vec![row(None)]);
    let mut asked = ask(&unlisted, true);
    let read = sign_in(&mut unlisted, &asked, &done());
    relist(&mut unlisted, read, row(None));
    asked.scopes.remove(0);
    let still = phase(&asked, &unlisted);
    assert_eq!(still.line(), Some("Still missing: mail.settings."));
    assert!(still.offers(&asked));

    // Something else is missing now, which that sign-in never asked for.
    asked.scopes = vec![scope("mail.other", None)];
    assert_eq!(phase(&asked, &unlisted), Phase::Asks);
}

/// A box left unticked at the service changes nothing: it is named, and the
/// button stays.
#[test]
fn a_box_left_unticked_is_named_and_offered_again() {
    let mut vault = vault(vec![row(None)]);
    let ask = ask(&vault, false);
    let event = json!({"event": "failed", "reason": "scope_not_granted",
                       "missing_scopes": ["mail.modify"]});
    assert!(sign_in(&mut vault, &ask, &event).is_none());
    let failed = phase(&ask, &vault);
    assert_eq!(
        failed.line(),
        Some(
            "These permissions weren\u{2019}t allowed, so nothing was changed: Read and change \
             your email."
        )
    );
    assert!(failed.offers(&ask) && !failed.is_done());
}

#[test]
fn only_permissions_with_words_are_listed_as_not_allowed() {
    let worded = scope("mail.modify", Some("Read and change your email"));
    let bare = scope("mail.settings", None);
    assert_eq!(
        lacking("Gmail", &[bare.clone(), worded]),
        Some((
            "This sign-in doesn\u{2019}t allow Gmail to:".to_owned(),
            vec!["Read and change your email"]
        ))
    );
    assert_eq!(lacking("Gmail", &[bare]), None);
}
