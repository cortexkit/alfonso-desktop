//! Tests of `crate::vault_view` that need a page: its words, rows or controls.

use crate::vault_view::*;
use crate::wire::consent::card;
use crate::wire::vault_approval::Duration;
use serde_json::Value;

struct Known;

impl Names for Known {
    fn agent(&self, id: &str) -> Option<String> {
        (id == "agent-A").then(|| "Alma".into())
    }
    fn computer(&self, _: &str) -> Option<String> {
        None
    }
    fn this_computer(&self) -> Option<String> {
        Some("studio".into())
    }
}

/// The same card asked for by a Fonso's worker reads as the Fonso's, and
/// says that a worker asks.
#[test]
fn a_workers_sudo_card_names_the_fonso_it_works_for() {
    let reply: Value = serde_json::from_slice(fixture_bytes!(
        "local-secret-cards-served-v1.3/sudo-vault-worker-get-pending.json"
    ))
    .unwrap();
    let card = card(&reply).unwrap();
    let shown = |head| {
        view(card.vault.as_ref().unwrap(), card.expires_at, head, &Known)
            .with_job(card.worker_title.as_deref())
    };
    let view = shown(card.agent.as_deref());
    assert_eq!(view.problem, None);
    assert_eq!(view.items[0].durations, [Duration::Once]);
    // The vault's request names no Fonso. The part that says who asks
    // must then agree with the dialog's head, not say that none was named.
    assert_eq!(
        view.items[0].agent,
        Some(AgentLine {
            text: "A worker of Alma".into(),
            agent: Some("agent-A".into()),
            note: Some("Its job: Update packages".into()),
        })
    );
    assert_eq!(
        shown(None).items[0].agent.as_ref().unwrap().text,
        "No Fonso was named"
    );
    assert!(card.via_worker);
    // What a Fonso asks for from another computer happens there.
    let mut own = card.clone();
    own.via_worker = false;
    let who = |card: &_, computer| {
        crate::panes::ask_dialog::approval::who_asks(Some(card), Some("Maple"), computer)
    };
    assert_eq!(who(&own, None).as_deref(), Some("Maple"));
    assert_eq!(
        who(&own, Some("Harbor")).as_deref(),
        Some("Maple on Harbor")
    );
    let worker = who(&card, Some("Harbor"));
    assert_eq!(worker.as_deref(), Some("One of Maple's workers on Harbor"));
    own.every_computer = true;
    assert_eq!(who(&own, Some("Harbor")).as_deref(), Some("Maple"));
    assert_eq!(
        crate::panes::ask_dialog::approval::who_asks(Some(&card), None, None).as_deref(),
        Some("One of Build coordinator's workers")
    );
}
