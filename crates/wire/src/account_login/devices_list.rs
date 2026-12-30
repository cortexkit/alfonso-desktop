//! The non-interactive list of computers that have signed in to the account.

use serde::Deserialize;

use super::UNKNOWN_ARGUMENTS;

pub fn args() -> Vec<String> {
    ["account", "devices", "list", "--json"]
        .map(str::to_owned)
        .into()
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Computer {
    pub key_id: String,
    pub name: String,
    pub this_computer: bool,
    pub added_at_ms: i64,
    pub last_used_at_ms: Option<i64>,
    pub connected: Option<bool>,
    pub pairing_fingerprint: Option<String>,
    pub connected_name: Option<String>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Refusal {
    pub code: String,
    pub message: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Read {
    Listed {
        account: String,
        computers: Vec<Computer>,
    },
    Refused(Refusal),
    Unsupported,
    Unreadable,
}

impl Read {
    /// Whether this answer says who is in the account: a list, or that this
    /// computer is in no account. Anything else, such as a service that
    /// can't be reached for a moment, says nothing about the last list.
    pub fn settles(&self) -> bool {
        match self {
            Self::Listed { .. } | Self::Unsupported => true,
            Self::Refused(refusal) => {
                matches!(
                    refusal.code.as_str(),
                    "not_signed_in" | "waiting_for_approval"
                )
            }
            Self::Unreadable => false,
        }
    }
}

#[derive(Deserialize)]
struct Reply {
    v: u32,
    account: Option<String>,
    computers: Option<Vec<Computer>>,
    error: Option<Refusal>,
}

pub fn decode(exit: Option<i32>, stdout: &[u8]) -> Read {
    if exit == Some(UNKNOWN_ARGUMENTS) {
        return Read::Unsupported;
    }
    let Ok(reply) = serde_json::from_slice::<Reply>(stdout) else {
        return Read::Unreadable;
    };
    // The command gives some refusals on stdout even when it exits unsuccessfully.
    match (reply.v, exit, reply.account, reply.computers, reply.error) {
        (1, Some(0), Some(account), Some(computers), None) if !account.is_empty() => {
            Read::Listed { account, computers }
        }
        (1, Some(0 | 1), _, None, Some(error)) => Read::Refused(error),
        _ => Read::Unreadable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_pinned_computers() {
        let stdout = include_bytes!("../../../../fixtures/devices-list-json-v1/computers.json");
        let Read::Listed { account, computers } = decode(Some(0), stdout) else {
            panic!("expected a list of computers");
        };
        assert_eq!(account, "01ARZ3NDEKTSV4RRFFQ69G5FAV");
        assert_eq!(computers.len(), 3);
        let [study, server, laptop] = computers.as_slice() else {
            unreachable!();
        };
        assert_eq!(study.key_id, "01K00000000000000000000F01");
        assert_eq!(study.name, "Study");
        assert_eq!(study.connected, Some(true));
        assert_eq!(
            study.pairing_fingerprint.as_deref(),
            Some("72cd6e8422c407fb6d098690f1130b7d")
        );
        assert_eq!(study.connected_name.as_deref(), Some("Beech"));
        assert_eq!(study.added_at_ms, 1893456000001);
        assert_eq!(study.last_used_at_ms, None);
        assert!(server.this_computer);
        assert_eq!(server.connected, Some(false));
        assert_eq!(server.connected_name, None);
        assert!(!laptop.this_computer);
        assert_eq!(laptop.connected, None);
        assert_eq!(laptop.connected_name, None);
    }

    #[test]
    fn reads_each_pinned_refusal_with_its_exit_status() {
        let pinned = [
            (
                0,
                include_bytes!("../../../../fixtures/devices-list-json-v1/not-signed-in.json")
                    .as_slice(),
                "not_signed_in",
                "Not signed in. Run `ck account login`.",
            ),
            (
                1,
                include_bytes!("../../../../fixtures/devices-list-json-v1/unreachable.json")
                    .as_slice(),
                "unreachable",
                "connection failed",
            ),
            (
                1,
                include_bytes!("../../../../fixtures/devices-list-json-v1/vault-locked.json")
                    .as_slice(),
                "vault_error",
                "The Credential Vault is locked. Enter its password with `ck auth unlock`.",
            ),
        ];
        for (exit, bytes, code, message) in pinned {
            assert_eq!(
                decode(Some(exit), bytes),
                Read::Refused(Refusal {
                    code: code.into(),
                    message: message.into()
                })
            );
        }
    }

    #[test]
    fn distinguishes_old_programs_from_unreadable_answers_and_allows_a_connected_name() {
        let bytes = br#"{"v":1,"account":"account","computers":[{"key_id":"key","name":"Laptop","this_computer":false,"added_at_ms":12,"last_used_at_ms":13,"connected":true,"connected_name":"Home"}]}"#;
        assert_eq!(decode(Some(2), b""), Read::Unsupported);
        assert_eq!(decode(Some(1), bytes), Read::Unreadable);
        assert_eq!(decode(Some(0), b"this is not JSON"), Read::Unreadable);
        let Read::Listed { computers, .. } = decode(Some(0), bytes) else {
            panic!("expected a list of computers");
        };
        assert_eq!(computers[0].connected_name.as_deref(), Some("Home"));
        assert_eq!(computers[0].last_used_at_ms, Some(13));
    }
}
