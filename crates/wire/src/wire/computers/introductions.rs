//! The introduction information carried with the paired-device inventory.

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use subc_client_rs::{CallError, CallOptions, SubcConsumer};

use super::super::pairing::AlsoPair;
use super::super::{
    Op, call_options, log_write_refusal, maybe_sent, operator_confirmation, request,
};
use super::{DeviceEvent, Inventory, device_notice};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct IntroducedBy {
    pub fingerprint: String,
    /// An introducer can still be known by key after its name is gone.
    pub name: Option<String>,
}

macro_rules! open_words {
    ($name:ident { $($word:literal => $variant:ident),+ $(,)? }) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum $name {
            $($variant,)+
            Other(String),
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
                let word = String::deserialize(input)?;
                Ok(match word.as_str() {
                    $($word => Self::$variant,)+
                    _ => Self::Other(word),
                })
            }
        }
    };
}

open_words!(LinkState {
    "not_paired" => NotPaired,
    "waiting" => Waiting,
    "refused" => Refused,
});

open_words!(WaitingFor {
    "connection" => Connection,
    "person" => Person,
    "account" => Account,
    "update" => Update,
});

open_words!(LinkReason {
    "declined" => Declined,
    "no_answer" => NoAnswer,
    "machine_already_paired" => MachineAlreadyPaired,
    "removed" => Removed,
    "changed" => Changed,
    "ended" => Ended,
    "unknown" => Unknown,
    "too_many" => TooMany,
});

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct MissingLink {
    pub left: String,
    pub right: String,
    pub state: LinkState,
    pub waiting_for: Option<WaitingFor>,
    pub on: Option<String>,
    pub reason: Option<LinkReason>,
}

impl MissingLink {
    pub fn pair(&self) -> Pair {
        Pair::new(&self.left, &self.right)
    }
}

pub(super) fn missing_links(
    member: Option<&Value>,
    unreadable: &mut Vec<String>,
) -> Option<Vec<MissingLink>> {
    let member = member?;
    let Some(rows) = member.as_array() else {
        unreadable.push("a missing-pair list this app cannot read".into());
        return None;
    };
    let mut links = Vec::new();
    for (row, value) in rows.iter().enumerate() {
        match MissingLink::deserialize(value) {
            Ok(link)
                if !link.left.is_empty() && !link.right.is_empty() && link.left != link.right =>
            {
                if matches!(link.state, LinkState::Other(_))
                    || matches!(link.waiting_for, Some(WaitingFor::Other(_)))
                    || matches!(link.reason, Some(LinkReason::Other(_)))
                {
                    log_line!("computers: unfamiliar missing pair: {link:?}");
                }
                links.push(link);
            }
            _ => unreadable.push(format!(
                "a missing pair this app cannot read (row {})",
                row + 1
            )),
        }
    }
    Some(links)
}

/// A pair has no direction: either ordering in an inventory names the same pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub left: String,
    pub right: String,
}

impl Pair {
    pub fn new(left: &str, right: &str) -> Self {
        let (left, right) = if left <= right {
            (left, right)
        } else {
            (right, left)
        };
        Self {
            left: left.into(),
            right: right.into(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    Confirmation(String),
    Declined,
    NotPaired,
    BadRequest,
    Refused,
    NotSent,
    Unanswered,
}

#[derive(Default)]
pub struct Attempt {
    pub sending: Option<Pair>,
    pub failed: Option<(Pair, [String; 2], Failure)>,
}

/// What a successful pairing said to follow, after its code session is put away.
pub struct Follow {
    pub generation: u64,
    pub peer_name: String,
    pub promised: Vec<AlsoPair>,
    pub inventory_fresh: bool,
    pub inventory_requested: bool,
}

/// The service accepted the request. The watch reports the eventual pairing.
#[derive(Deserialize)]
pub struct Started {
    pub introduction_id: String,
    state: String,
}

pub fn decode(bytes: &[u8]) -> Option<Started> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let started: Started = Started::deserialize(value.get("result").unwrap_or(&value)).ok()?;
    (started.state == "waiting" && !started.introduction_id.is_empty()).then_some(started)
}

pub fn refusal(error: &CallError) -> Failure {
    let CallError::Module(refused) = error else {
        return if maybe_sent(error) {
            Failure::Unanswered
        } else {
            Failure::NotSent
        };
    };
    log_write_refusal("callosum", Op::CallosumIntroduce.name(), refused);
    if operator_confirmation::declined(&refused.code, refused.detail.as_ref()) {
        return Failure::Declined;
    }
    if let Some(words) = operator_confirmation::sentence(refused) {
        return Failure::Confirmation(words);
    }
    match refused.code.as_str() {
        "fed_not_paired" => Failure::NotPaired,
        "fed_bad_request" => Failure::BadRequest,
        _ => Failure::Refused,
    }
}

pub struct Answer {
    pub result: Result<Started, Failure>,
    pub inventory: Option<Inventory>,
}

/// Sends the introduction once and, if its answer is lost or the pair no longer
/// exists locally, reads the paired devices once. It never sends another write.
pub async fn send_using<F: Future<Output = Result<Vec<u8>, CallError>>>(
    pair: &Pair,
    mut call: impl FnMut(Op, Value, CallOptions) -> F,
) -> Answer {
    let result = match call(
        Op::CallosumIntroduce,
        json!({ "left": pair.left, "right": pair.right }),
        CallOptions {
            timeout: super::super::pairing::CONFIRM_TIMEOUT,
            ..Default::default()
        },
    )
    .await
    {
        Ok(bytes) => decode(&bytes).ok_or(Failure::Unanswered),
        Err(error) => Err(refusal(&error)),
    };
    let inventory = if matches!(result, Err(Failure::Unanswered | Failure::NotPaired)) {
        match call(Op::CallosumDevicesRead, json!({}), call_options()).await {
            Ok(bytes) => match device_notice(&bytes) {
                Ok(DeviceEvent::Snapshot(held)) => Some(held),
                _ => None,
            },
            Err(_) => None,
        }
    } else {
        None
    };
    Answer { result, inventory }
}

pub async fn send(consumer: &SubcConsumer, epoch: u64, pair: &Pair) -> Answer {
    send_using(pair, async |op, params, options| {
        if consumer.current_epoch() != epoch {
            return Err(super::super::no_link());
        }
        let (target, identity, body) = request(op, &params);
        consumer.call(target, identity, body, options).await
    })
    .await
}

pub async fn read(consumer: &SubcConsumer, epoch: u64) -> Option<Inventory> {
    if consumer.current_epoch() != epoch {
        return None;
    }
    let (target, identity, body) = request(Op::CallosumDevicesRead, &json!({}));
    let bytes = consumer
        .call(target, identity, body, call_options())
        .await
        .ok()?;
    match device_notice(&bytes).ok()? {
        DeviceEvent::Snapshot(inventory) if consumer.current_epoch() == epoch => Some(inventory),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
