//! A served flow card for the tests here and in the crates above.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};

use crate::wire::consent::Card;

/// Basal's served card for a new flow, carrying one connect statement per
/// `(provider, connect_ref)`, as Basal files them since the vault's connect
/// flow: the statements' canonical bytes on `flowInstall.secrets`.
pub fn flow_card(needs: &[(&str, &str)], expires_at_ms: i64) -> Card {
    let served: Value = serde_json::from_slice(fixture_bytes!(
        "basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json"
    ))
    .unwrap();
    let mut card = served["result"].clone();
    let install = &mut card["flowInstall"];
    let flow = json!({
        "code_hash": install["code_hash"],
        "flow_id": install["flow_id"],
        "install_id": "00000000000000000000000000000003",
        "version": install["version"],
    });
    let secrets: Vec<Value> = needs
        .iter()
        .enumerate()
        .map(|(at, (provider, connect_ref))| {
            let request_id = format!("01HF7YAT0000000000000000C{at}");
            let statement = json!({
                "connect": {"connect_ref": connect_ref, "name": "key", "provider": provider},
                "durations": ["version"],
                "flow": flow,
                "member_id": "fed-computer:22222222222222222222222222222222",
                "request_expires_at_ms": expires_at_ms,
                "request_id": request_id,
                "use": {"host": "api.example.com", "location": "authorization_bearer",
                        "methods": ["GET"], "path_prefix": "/v1"},
                "v": "ck-secret-flow-connect-statement/v1",
            });
            // serde_json's map keeps keys sorted, which is the canonical
            // order for these ASCII keys.
            let bytes = serde_json::to_vec(&statement).unwrap();
            json!({"request_id": request_id, "statement_b64url": URL_SAFE_NO_PAD.encode(bytes)})
        })
        .collect();
    install["flow_identity"] = flow;
    install["secrets"] = json!(secrets);
    card["expiresAtMs"] = json!(expires_at_ms);
    crate::wire::consent::card(&card).unwrap()
}
