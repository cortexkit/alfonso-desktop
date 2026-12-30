//! Checked facts for key use by one pending automation install: what the
//! person sees and, for a vault whose permissions hold on all computers, the
//! exact things a press of its Allow signs ([`crate::signable`]).

use std::{collections::BTreeSet, sync::Arc};

use serde_json::Value;

use super::{
    ConnectNeed, FlowIdentity, MOST_ITEMS, SecretStatement, SecretUse, VaultCard, flow, flow_entry,
    keys, statement_json,
};
use crate::{
    grant_review::plain_name,
    signable::SignedRecord,
    vault_view,
    wire::{consent::Card, secret_rule, vault_approval},
};

mod grant;

#[derive(Debug, PartialEq)]
pub struct FlowKeyReview {
    pub card_id: String,
    pub round: u64,
    pub flow: FlowIdentity,
    pub expires_at_ms: i64,
    pub uses: Vec<FlowKeyUse>,
    /// The Connected Devices fingerprint named by the statements, not a daemon ID.
    pub member_fingerprint: Option<String>,
    /// The daemon machine ID named by the grants, not a Connected Devices fingerprint.
    pub machine_id: Option<String>,
    /// When the last of the records was issued; zero without any.
    issued_at_ms: i64,
    /// The checked records of the saved keys, in the card's order.
    records: Vec<(String, SignedRecord)>,
    /// The checked statements of a vault whose permissions hold on all
    /// computers, in the card's order. A home vault's are answered by the
    /// vault's own reading of the card and aren't here.
    statements: Vec<vault_approval::Statement>,
}

#[derive(Debug, PartialEq)]
pub struct FlowKeyUse {
    pub request_id: String,
    pub expires_at_ms: i64,
    pub kind: FlowKeyKind,
    item: Option<vault_view::ItemView>,
}

#[derive(Debug, PartialEq)]
pub enum FlowKeyKind {
    SavedKey {
        id: String,
        binding: SavedKeyBinding,
        destination: KeyDestination,
    },
    Connection {
        provider: String,
        connect_ref: String,
        destination: KeyDestination,
    },
    /// A secret the automation names itself, used as an API key.
    Secret {
        name: String,
        grant_id: String,
        destination: KeyDestination,
    },
    /// A sign-in the automation names itself, for one site.
    SiteLogin {
        name: String,
        grant_id: String,
        origin: String,
    },
    Ordinary(Box<SecretStatement>),
}

#[derive(Debug, PartialEq, Eq)]
pub enum SavedKeyBinding {
    Statement { incarnation: String },
    Grant { grant_id: String },
}

#[derive(Debug, PartialEq, Eq)]
pub struct KeyDestination {
    pub host: String,
    pub path_prefix: String,
    /// The port the key is sent to, when the rule names one.
    pub port: Option<secret_rule::Port>,
    pub methods: Vec<String>,
    pub location: String,
}

impl KeyDestination {
    fn lines(&self) -> Vec<String> {
        let Self {
            host,
            path_prefix,
            port,
            methods,
            location,
        } = self;
        let reached = secret_rule::used_on(host, *port, path_prefix);
        let (before, after) = vault_view::location_lines(location);
        let requests = format!("Only {} requests", methods.join(", "));
        [Some(reached), Some(requests), before.or(after)]
            .into_iter()
            .flatten()
            .collect()
    }
}

impl FlowKeyUse {
    /// Entry wording for a key, sign-in or connection. An ordinary secret uses
    /// the existing vault item at the same served index, with its normal words.
    pub fn item(&self) -> Option<&vault_view::ItemView> {
        self.item.as_ref()
    }

    pub fn is_expired_at(&self, now_ms: i64) -> bool {
        now_ms >= self.expires_at_ms
    }

    fn entry(request_id: String, expires_at_ms: i64, kind: FlowKeyKind, heading: String) -> Self {
        let (caption, named, use_lines) = match &kind {
            FlowKeyKind::SavedKey {
                id, destination, ..
            } => ("Saved key", Some(("Key ID", id)), destination.lines()),
            FlowKeyKind::Connection {
                provider,
                destination,
                ..
            } => (
                "Connection",
                Some(("Provider", provider)),
                destination.lines(),
            ),
            FlowKeyKind::Secret { destination, .. } => ("Secret", None, destination.lines()),
            FlowKeyKind::SiteLogin { origin, .. } => (
                "Site login",
                None,
                vec![format!("Used to sign in at {origin}")],
            ),
            FlowKeyKind::Ordinary(_) => unreachable!("an entry names what it uses"),
        };
        let item = vault_view::ItemView {
            request_id: request_id.clone(),
            expires_at: expires_at_ms,
            agent: None,
            asked_from: None,
            rows: named
                .filter(|(_, value)| **value != heading)
                .map(|(label, value)| (label.into(), value.clone()))
                .into_iter()
                .collect(),
            secret: Some((heading, caption.into())),
            // An automation's card lists its keys in words, with no picture.
            place: None,
            use_lines,
            program_input: None,
            claims: Vec::new(),
            coverage: None,
            durations: Vec::new(),
            records: Vec::new(),
        };
        Self {
            request_id,
            expires_at_ms,
            kind,
            item: Some(item),
        }
    }

    fn statement(statement: &SecretStatement) -> Option<Self> {
        let request_id = statement.request_id.clone();
        let expires_at_ms = statement.request_expires_at_ms;
        if statement.credential_id.is_none() && statement.connect.is_none() {
            // Unknown secret kinds can carry opaque fields. Do not copy those
            // fields to a review or imply that the complete use was checked.
            return (!matches!(statement.use_, SecretUse::Other(_))).then(|| Self {
                request_id,
                expires_at_ms,
                kind: FlowKeyKind::Ordinary(Box::new(statement.clone())),
                item: None,
            });
        }
        let SecretUse::ApiKey {
            rules,
            location,
            methods,
        } = &statement.use_
        else {
            return None;
        };
        let [rule] = rules.as_slice() else {
            return None;
        };
        let destination = KeyDestination {
            host: rule.host.clone(),
            path_prefix: rule.path_prefix.clone(),
            port: rule.port,
            location: location.clone(),
            methods: methods.clone(),
        };
        let (kind, heading) = if let Some(ConnectNeed {
            provider,
            connect_ref,
            name,
        }) = &statement.connect
        {
            (
                FlowKeyKind::Connection {
                    provider: provider.clone(),
                    connect_ref: connect_ref.clone(),
                    destination,
                },
                name,
            )
        } else {
            let id = statement.credential_id.as_ref()?;
            let secret = statement.secret.as_ref()?;
            (
                FlowKeyKind::SavedKey {
                    id: id.clone(),
                    binding: SavedKeyBinding::Statement {
                        incarnation: secret.incarnation.clone(),
                    },
                    destination,
                },
                &secret.name,
            )
        };
        Some(Self::entry(
            request_id,
            expires_at_ms,
            kind,
            heading.clone(),
        ))
    }
}

impl FlowKeyReview {
    /// Takes the original card after the wire reader has checked it for
    /// duplicate members. Reuse typed home statements, never their summaries.
    pub(in crate::wire) fn read(record: &Value, card: &Card) -> Option<Arc<Self>> {
        if card.kind != "flow_install"
            || card.state != "pending"
            || !plain_name(&card.id)
            || [
                "result",
                "error",
                "alreadyAnswered",
                "elicitation",
                "answeredChoiceId",
                "answeredAtMs",
                "answeredDevice",
                "answeredSurface",
            ]
            .iter()
            .any(|key| record.get(*key).is_some())
        {
            return None;
        }
        let expires_at_ms = card.expires_at?;
        let review = match card.vault.as_ref()? {
            Ok(VaultCard::FlowSecrets { flow, items }) => {
                if !items.iter().any(|item| {
                    item.decoded.credential_id.is_some() || item.decoded.connect.is_some()
                }) {
                    return None;
                }
                let mut review = Self::new(card, flow.clone(), expires_at_ms)?;
                for item in items {
                    review.statement(&item.decoded)?;
                }
                review
            }
            Err(_) => {
                if ["secretUse", "vaultAccess"]
                    .iter()
                    .any(|key| record.get(*key).is_some())
                {
                    return None;
                }
                let install = &record["flowInstall"];
                let mut review =
                    Self::new(card, flow(&install["flow_identity"]).ok()?, expires_at_ms)?;
                review.fleet_uses(&install["secrets"], record["createdAtMs"].as_i64()?)?;
                review
            }
            _ => return None,
        };
        if review.uses.iter().map(|one| one.expires_at_ms).min() != Some(expires_at_ms) {
            return None;
        }
        let mut requests = BTreeSet::new();
        if !review
            .uses
            .iter()
            .all(|one| plain_name(&one.request_id) && requests.insert(&one.request_id))
        {
            return None;
        }
        Some(Arc::new(review))
    }

    fn new(card: &Card, flow: FlowIdentity, expires_at_ms: i64) -> Option<Self> {
        (plain_name(&flow.flow_id) && plain_name(&flow.install_id)).then(|| Self {
            card_id: card.id.clone(),
            round: card.round,
            flow,
            expires_at_ms,
            uses: Vec::new(),
            member_fingerprint: None,
            machine_id: None,
            issued_at_ms: 0,
            records: Vec::new(),
            statements: Vec::new(),
        })
    }

    fn fleet_uses(&mut self, values: &Value, filed_at_ms: i64) -> Option<()> {
        let entries = values.as_array()?;
        if entries.is_empty() || entries.len() > MOST_ITEMS {
            return None;
        }
        let mut grants = BTreeSet::new();
        for entry in entries {
            let request_id = entry["request_id"].as_str()?;
            if let Some(encoded) = entry["statement_b64url"].as_str() {
                keys(entry, &["request_id", "statement_b64url"], &[]).ok()?;
                let statement = flow_entry::fleet_statement(&statement_json(encoded).ok()?).ok()?;
                if statement.request_id != request_id
                    || statement.request_expires_at_ms < filed_at_ms
                {
                    return None;
                }
                self.statement(&statement)?;
                self.statements.push(vault_approval::Statement {
                    request_id: request_id.into(),
                    statement_b64url: encoded.into(),
                });
            } else {
                keys(entry, &["request_id", "grant"], &[]).ok()?;
                let checked = grant::read(&entry["grant"], &self.flow, request_id, filed_at_ms)?;
                if !grants.insert(checked.grant_id.clone()) {
                    return None;
                }
                same(&mut self.machine_id, &checked.machine_id)?;
                self.issued_at_ms = self.issued_at_ms.max(checked.issued_at_ms);
                self.records.push((checked.grant_id, checked.signed));
                self.uses.push(checked.key_use);
            }
        }
        Some(())
    }

    /// The checked records, each with the ID it is stored under.
    pub(crate) fn records(&self) -> &[(String, SignedRecord)] {
        &self.records
    }

    pub(crate) fn statements(&self) -> &[vault_approval::Statement] {
        &self.statements
    }

    pub(crate) fn issued_at_ms(&self) -> i64 {
        self.issued_at_ms
    }

    /// Whether a press of the card's Allow signs what it asks for, rather
    /// than leaving it to the vault's own question on this computer.
    pub fn is_signed(&self) -> bool {
        !self.records.is_empty() || !self.statements.is_empty()
    }

    /// How many saved keys and how many connections the automation uses.
    pub(crate) fn counts(&self) -> (usize, usize) {
        let connection = |one: &&FlowKeyUse| matches!(one.kind, FlowKeyKind::Connection { .. });
        let connections = self.uses.iter().filter(connection).count();
        (self.uses.len() - connections, connections)
    }

    fn statement(&mut self, statement: &SecretStatement) -> Option<()> {
        if statement.flow.as_ref() != Some(&self.flow) {
            return None;
        }
        let fingerprint = statement.member_id.strip_prefix("fed-computer:")?;
        same(&mut self.member_fingerprint, fingerprint)?;
        self.uses.push(FlowKeyUse::statement(statement)?);
        Some(())
    }
}

fn same(slot: &mut Option<String>, id: &str) -> Option<()> {
    match slot {
        Some(expected) => (expected == id).then_some(()),
        None => {
            *slot = Some(id.to_owned());
            Some(())
        }
    }
}
