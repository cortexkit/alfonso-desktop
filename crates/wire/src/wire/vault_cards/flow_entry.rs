//! The two flow statements that name a Sign-ins & keys entry rather than an
//! automation's own named secret. A credential statement names one stored
//! entry by its id; a connect statement names a provider and the install
//! card's reference, and the flow may use whatever the person connects for it
//! under that reference. Both are read as strictly as the original flow
//! statement: exactly the vault's key set, its one duration, and the simple
//! API-key use a flow on the vault's own computer has.

use serde_json::Value;

use super::{
    ConnectNeed, Read, SecretRef, SecretStatement, SecretUse, StatementVersion, UNREADABLE, flow,
    hex_text, integer, keys, member, require, secret_use, strings, text,
};
use crate::grant_review::plain_name;
use crate::wire::vault_approval::Duration;

const CREDENTIAL: &str = "ck-secret-flow-credential-statement/v1";
const CONNECT: &str = "ck-secret-flow-connect-statement/v1";
const FLEET_CREDENTIAL: &str = "ck-secret-flow-credential-statement/v2";
const FLEET_CONNECT: &str = "ck-secret-flow-connect-statement/v2";

/// The statement `value` is, when it is one of these two kinds; None leaves
/// it to the original flow statement's reading.
pub(super) fn statement(value: &Value) -> Option<Read<SecretStatement>> {
    let named = match value["v"].as_str() {
        Some(CREDENTIAL) => "credential",
        Some(CONNECT) => "connect",
        _ => return None,
    };
    Some(read(value, named, false))
}

/// A fleet entry is read for display only. The approval reader above does not
/// recognize these kinds, even when every other field looks like a home entry.
pub(super) fn fleet_statement(value: &Value) -> Read<SecretStatement> {
    let named = match value["v"].as_str() {
        Some(FLEET_CREDENTIAL) => "credential",
        Some(FLEET_CONNECT) => "connect",
        _ => return Err(UNREADABLE.into()),
    };
    require(value["mode"] == "fleet")?;
    let statement = read(value, named, true)?;
    let SecretUse::ApiKey {
        rules, location, ..
    } = &statement.use_
    else {
        return Err(UNREADABLE.into());
    };
    let [rule] = rules.as_slice() else {
        return Err(UNREADABLE.into());
    };
    rule.check_signed(location)?;
    require(
        match (
            &statement.credential_id,
            &statement.secret,
            &statement.connect,
        ) {
            (Some(id), Some(secret), None) => plain_name(id) && plain_name(&secret.name),
            (None, None, Some(connect)) => {
                plain_name(&connect.provider)
                    && plain_name(&connect.name)
                    && plain_name(&connect.connect_ref)
            }
            _ => false,
        },
    )?;
    Ok(statement)
}

fn read(value: &Value, named: &str, fleet: bool) -> Read<SecretStatement> {
    let mut required = vec![
        "v",
        named,
        "durations",
        "flow",
        "member_id",
        "request_expires_at_ms",
        "request_id",
        "use",
    ];
    if fleet {
        required.push("mode");
    }
    keys(value, &required, &[])?;
    let (secret, connect, credential_id) = if named == "credential" {
        let credential = &value["credential"];
        keys(credential, &["id", "incarnation", "name"], &[])?;
        let id = text(&credential["id"])?;
        require(!id.is_empty())?;
        (
            Some(SecretRef {
                // The entry is used the way an API key is: the statement's
                // use names the host, path and where the key goes.
                kind: "agent_api_key".into(),
                name: text(&credential["name"])?,
                incarnation: hex_text(&credential["incarnation"], 32)?,
            }),
            None,
            Some(id),
        )
    } else {
        let connect = &value["connect"];
        keys(connect, &["connect_ref", "name", "provider"], &[])?;
        let need = ConnectNeed {
            provider: text(&connect["provider"])?,
            connect_ref: text(&connect["connect_ref"])?,
            name: text(&connect["name"])?,
        };
        require(!need.provider.is_empty() && !need.connect_ref.is_empty())?;
        (None, Some(need), None)
    };
    // A flow is approved until its next version, and only that.
    let durations = strings(&value["durations"])?;
    require(durations == ["version"])?;
    let use_ = secret_use(&value["use"], "agent_api_key", StatementVersion::V1, true)?;
    require(matches!(use_, SecretUse::ApiKey { .. }))?;
    Ok(SecretStatement {
        version: if fleet {
            StatementVersion::V2
        } else {
            StatementVersion::V1
        },
        request_id: text(&value["request_id"])?,
        agent_id: None,
        flow: Some(flow(&value["flow"])?),
        member_id: member(&value["member_id"])?,
        asking_member_id: None,
        request_expires_at_ms: integer(&value["request_expires_at_ms"])
            .map_err(|_| UNREADABLE.to_string())?,
        secret,
        scope: None,
        coverage: None,
        durations: vec![Duration::Version],
        use_,
        connect,
        credential_id,
        sign_in: false,
    })
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use serde_json::{Value, json};

    use super::super::{ConnectNeed, Rule, statement_json, statement_sha256};
    use super::*;

    /// The vault's canonical signed bytes for each kind, as pinned.
    fn vectors() -> Vec<(String, Vec<u8>, String)> {
        let pinned: Value = serde_json::from_slice(fixture_bytes!(
            "secret-flow-credential-v1/secret-flow-credential-v1.json"
        ))
        .unwrap();
        pinned["vectors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|vector| {
                let hex = vector["statement_jcs_hex"].as_str().unwrap();
                let bytes = (0..hex.len())
                    .step_by(2)
                    .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
                    .collect();
                (
                    vector["case"].as_str().unwrap().to_owned(),
                    bytes,
                    vector["statement_sha256"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    fn decoded(bytes: &[u8]) -> Read<SecretStatement> {
        let encoded = URL_SAFE_NO_PAD.encode(bytes);
        let value = statement_json(&encoded)?;
        statement(&value).expect("one of the two kinds")
    }

    #[test]
    fn the_vaults_signed_bytes_read_and_hash_as_pinned() {
        let vectors = vectors();
        assert_eq!(vectors.len(), 2);
        for (case, bytes, sha256) in vectors {
            let encoded = URL_SAFE_NO_PAD.encode(&bytes);
            // The bytes are canonical as the app checks them, so the escaped
            // quote and backslash in the flow's names survive unchanged.
            assert_eq!(statement_sha256(&encoded).unwrap(), sha256, "{case}");
            let statement = decoded(&bytes).unwrap();
            let flow = statement.flow.as_ref().unwrap();
            assert_eq!(flow.flow_id, "crash \"watcher\"");
            assert_eq!(flow.install_id, "install\\A");
            assert_eq!(statement.durations, [Duration::Version]);
            match case.as_str() {
                "cred" => {
                    assert_eq!(statement.request_id, "01HF7YAT000000000000000001");
                    assert_eq!(
                        statement.credential_id.as_deref(),
                        Some("tokenkey:appstoreconnect:release")
                    );
                    let secret = statement.secret.unwrap();
                    assert_eq!(secret.name, "crash-key");
                    assert_eq!(secret.incarnation, "00000000000000000000000000000149");
                    assert_eq!(statement.connect, None);
                    assert_eq!(
                        statement.use_,
                        SecretUse::ApiKey {
                            rules: vec![Rule::of("api.appstoreconnect.apple.com", "/v1/apps")],
                            location: "authorization_bearer".into(),
                            methods: vec!["GET".into(), "POST".into()],
                        }
                    );
                }
                "connect" => {
                    assert_eq!(statement.request_id, "01HF7YAT000000000000000002");
                    assert_eq!(
                        statement.connect,
                        Some(ConnectNeed {
                            provider: "appstoreconnect".into(),
                            connect_ref: "card:crash.1".into(),
                            name: "crash-key".into(),
                        })
                    );
                    assert_eq!(statement.secret, None);
                    assert_eq!(statement.credential_id, None);
                }
                other => panic!("an unknown case {other}"),
            }
        }
    }

    /// The connect statement as provider-flow.json records it, with its
    /// placeholders filled, reads too: the same key set as the pinned bytes.
    #[test]
    fn the_recorded_connect_statement_reads() {
        let samples: Value =
            serde_json::from_slice(fixture_bytes!("connect-flow-v1/provider-flow.json")).unwrap();
        let mut value = samples["secret.request_flow_approval"]["by_provider"]["statement"].clone();
        value["request_id"] = json!("01HF7YAT000000000000000003");
        let statement = statement(&value).unwrap().unwrap();
        assert_eq!(
            statement.connect.unwrap(),
            ConnectNeed {
                provider: "openai".into(),
                connect_ref: "install-card:01".into(),
                name: "key".into(),
            }
        );
    }

    #[test]
    fn a_statement_outside_the_vaults_grammar_is_unreadable() {
        let connect = vectors()
            .into_iter()
            .find(|(case, ..)| case == "connect")
            .unwrap()
            .1;
        let base: Value = serde_json::from_slice(&connect).unwrap();
        type Change = (&'static str, fn(&mut Value));
        let changes: [Change; 6] = [
            ("an extra key", |v| v["agent_id"] = json!("agent-A")),
            ("a missing provider", |v| {
                v["connect"].as_object_mut().unwrap().remove("provider");
            }),
            ("an empty reference", |v| {
                v["connect"]["connect_ref"] = json!("")
            }),
            ("another duration", |v| v["durations"] = json!(["once"])),
            ("a use without methods", |v| {
                v["use"].as_object_mut().unwrap().remove("methods");
            }),
            ("both entry and provider", |v| {
                v["credential"] = json!({"id": "x", "incarnation": "0", "name": "n"});
            }),
        ];
        for (why, change) in changes {
            let mut value = base.clone();
            change(&mut value);
            assert!(statement(&value).unwrap().is_err(), "{why}");
        }
    }
}
