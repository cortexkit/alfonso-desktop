//! The local service's control-channel list of devices that may approve here.

use super::{
    Op,
    conn::{CallError, SubcConsumer},
};

pub use subc_control::approver::{ApproverDevice, ApproverList, ApproverOp, ApproverRow};

pub fn offered(subc_ops: &[String]) -> bool {
    [Op::ApproverList, Op::ApproverDecide]
        .iter()
        .all(|op| subc_ops.iter().any(|name| name == op.name()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub id: String,
    pub allow: bool,
    pub revision: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    OldRevision,
    MissingDevice,
    ThisComputer,
    VaultKey,
    Refused,
    LostAnswer,
}

fn failure(error: CallError) -> Failure {
    match error {
        CallError::Module(refusal) => match refusal.code.as_str() {
            subc_control::approver::REVISION_OLD => Failure::OldRevision,
            subc_control::approver::ID_UNKNOWN => Failure::MissingDevice,
            subc_control::approver::LOCAL_REQUIRED => Failure::ThisComputer,
            subc_control::approver::CANNOT_ALLOW => Failure::VaultKey,
            _ => Failure::Refused,
        },
        // Even an unreadable reply can follow a decision the service took.
        _ => Failure::LostAnswer,
    }
}

pub async fn read(consumer: &SubcConsumer) -> Result<ApproverList, Failure> {
    consumer.approver_list().await.map_err(failure)
}

pub async fn decide(consumer: &SubcConsumer, decision: &Decision) -> Result<ApproverList, Failure> {
    // The SDK sends this once, even if the answer never reaches us.
    consumer
        .approver_decide(&decision.id, decision.allow, &decision.revision)
        .await
        .map_err(failure)
}

#[cfg(test)]
mod tests;
