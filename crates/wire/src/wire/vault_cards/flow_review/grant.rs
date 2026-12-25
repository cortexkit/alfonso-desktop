use std::collections::BTreeMap;

use cingulate_grant::{
    Decision, Effect, GrantPayload, Holder, RecordFacts, SecretKind, SubjectKind,
};
use cortexkit_fleet_records::{Computers, Record};
use serde_json::Value;

use super::{FlowIdentity, FlowKeyKind, FlowKeyUse, KeyDestination, SavedKeyBinding, keys};
use crate::{
    grant_review::{
        ANSWER_ISSUER, ANY_SOURCE, MAX_PAYLOAD_BYTES, MAX_RECORD_BYTES, add_name, decode_bounded,
        plain_name,
    },
    signable::SignedRecord,
    wire::secret_rule::Rule,
};

// Definition of the vault's use action. Its label alone does not identify it.
const USE_DIGEST: &str = "68830269f3dbeae0fb95c89a3522b703a9dde4cfd673c99db667954f3e4f8bbe";

pub(super) struct Checked {
    pub grant_id: String,
    pub machine_id: String,
    pub issued_at_ms: i64,
    pub signed: SignedRecord,
    pub key_use: FlowKeyUse,
}

pub(super) fn read(
    grant: &Value,
    flow: &FlowIdentity,
    request_id: &str,
    filed_at_ms: i64,
) -> Option<Checked> {
    keys(grant, &["record_b64url", "payload_b64url", "rows"], &[]).ok()?;
    let record = decode_bounded(grant["record_b64url"].as_str(), MAX_RECORD_BYTES)?;
    let signed = SignedRecord::decode(&record)?;
    let Record::Grant(record) = signed.record() else {
        return None;
    };
    let Computers::Listed(computers) = &record.computers else {
        return None;
    };
    let [computer] = computers.as_slice() else {
        return None;
    };
    let issued_at_ms = i64::try_from(record.issued_at_ms).ok()?;
    let deliver_until_ms = i64::try_from(record.deliver_until_ms).ok()?;
    if record.issuer != ANSWER_ISSUER
        || request_id == record.id
        || issued_at_ms > filed_at_ms
        || deliver_until_ms < filed_at_ms
    {
        return None;
    }
    let payload_bytes = decode_bounded(grant["payload_b64url"].as_str(), MAX_PAYLOAD_BYTES)?;
    let payload = GrantPayload::decode(
        &payload_bytes,
        RecordFacts {
            id: &record.id,
            computers,
            payload_digest: &record.payload_digest,
            issued_at_ms,
        },
    )
    .ok()?;
    if payload.issuer() != ANSWER_ISSUER
        || payload.decision() != Decision::Use
        || payload.expires_at_ms().is_some()
        || !payload.replaces().is_empty()
    {
        return None;
    }
    let [row] = payload.rows() else { return None };
    let Holder::Flow {
        machine_id,
        flow_id,
        install_id,
        version,
        code_hash,
    } = row.holder()
    else {
        return None;
    };
    if machine_id != computer
        || flow_id != &flow.flow_id
        || install_id != &flow.install_id
        || u64::try_from(*version).ok()? != flow.version
        || code_hash != &flow.code_hash
    {
        return None;
    }
    let [action] = row.actions() else { return None };
    if action.id != "use"
        || action.effect != Effect::Send
        || action.definition_digest != USE_DIGEST
        || action.label != "Use this secret"
        || row.resource().is_some()
        || !row.groups().is_empty()
    {
        return None;
    }
    let subject = row.subject();
    let destination = subject.destination.as_ref()?;
    if destination.machine_id.is_some() {
        return None;
    }
    let use_ = &destination.r#use;
    let grant_id = record.id.clone();
    let as_key = || {
        let rule = Rule::read(use_)?;
        Some(KeyDestination {
            host: rule.host,
            path_prefix: rule.path_prefix,
            port: rule.port,
            location: use_["location"].as_str()?.into(),
            methods: row.methods()?.to_vec(),
        })
    };
    let named = || plain_name(&subject.id).then(|| subject.id.clone());
    let kind = match (subject.kind, destination.kind) {
        (SubjectKind::Credential, SecretKind::AgentApiKey) => FlowKeyKind::SavedKey {
            id: subject.id.strip_prefix("credential:")?.into(),
            binding: SavedKeyBinding::Grant { grant_id },
            destination: as_key()?,
        },
        (SubjectKind::Secret, SecretKind::AgentApiKey) => FlowKeyKind::Secret {
            name: named()?,
            grant_id,
            destination: as_key()?,
        },
        (SubjectKind::Secret, SecretKind::SiteLogin) if row.methods().is_none() => {
            FlowKeyKind::SiteLogin {
                name: named()?,
                grant_id,
                origin: use_["origin"].as_str()?.into(),
            }
        }
        _ => return None,
    };

    // The vault's own reading stands beside the record. Only a saved key's
    // name is taken from it: another version of the library may have written
    // the rest. A secret has no name but its own, which the record holds.
    let mut names = BTreeMap::new();
    add_name(
        &grant["rows"][0]["subject"],
        "id",
        &subject.id,
        ANY_SOURCE,
        &mut names,
    );
    let heading = match &kind {
        FlowKeyKind::SavedKey { id, .. } => names.get(&subject.id).map_or(id, |name| &name.name),
        _ => &subject.id,
    };
    let heading = heading.clone();
    Some(Checked {
        grant_id: record.id.clone(),
        machine_id: machine_id.clone(),
        issued_at_ms,
        key_use: FlowKeyUse::entry(request_id.into(), deliver_until_ms, kind, heading),
        signed: signed.with_payload(&payload_bytes),
    })
}
