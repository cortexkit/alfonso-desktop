//! The vault's own replies to the signed paired requests of
//! `vault-app-approval-vectors-v1.1` read as the app reads a vault answer.
//! The one-hour grant's reply carries no expiry: the hour is in the signed
//! envelope, and the reply says only which requests were granted.

use super::*;

fn sample() -> Value {
    serde_json::from_slice(fixture_bytes!("claustrum-vault-app-approval-v1/cases.json")).unwrap()
}

fn body(sample: &Value, name: &str) -> Vec<u8> {
    let case = sample["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .expect("named owner sample");
    serde_json::to_vec(&case["body"]).unwrap()
}

fn request(op: super::super::Op, ids: &[&str]) -> ApprovalRequest {
    ApprovalRequest {
        op,
        params: Value::Null,
        ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        access_kind: None,
    }
}

#[test]
fn the_vaults_replies_to_paired_hour_flow_and_manifest_requests_read() {
    let sample = sample();
    let granted = |id: &str| ApprovalResult {
        request_id: id.into(),
        outcome: ApprovalOutcome::Granted,
    };
    assert_eq!(
        request(
            super::super::Op::VaultSecretApprove,
            &["01HF7YAT000000000000000001"]
        )
        .reply(&body(&sample, "app_secret_hour_approval")),
        Ok(ApprovalReply::Secrets(vec![granted(
            "01HF7YAT000000000000000001"
        )]))
    );
    assert_eq!(
        request(
            super::super::Op::VaultSecretApprove,
            &["01HF7YAT000000000000000001", "01HF7YAT000000000000000002"]
        )
        .reply(&body(&sample, "app_flow_secret_approval")),
        Ok(ApprovalReply::Secrets(vec![
            granted("01HF7YAT000000000000000001"),
            granted("01HF7YAT000000000000000002"),
        ]))
    );
    assert_eq!(
        request(
            super::super::Op::VaultManifestApprove,
            &["01HF7YAT000000000000000001"]
        )
        .reply(&body(&sample, "app_manifest_approval")),
        Ok(ApprovalReply::Manifest {
            proposal_id: "01HF7YAT000000000000000001".into(),
            manifest_sha256: "94cf894e17462cec09c737b042e3f2c42dbdd95ffdcae107b7b00bc7d9e6c8f3"
                .into(),
            version: 29,
        })
    );
}
