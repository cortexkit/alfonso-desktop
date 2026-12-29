//! Destinations for Details calls that know why they are being made.
//! The live dialog uses its existing route until its callers have that context.

use crate::wire::Op;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// An ordinary Details call at the displayed binding.
    Current,
    /// A read before starting a move, retiring, or removing a folder.
    BeforeWrite,
    /// A refresh or reconciliation after retiring or removing a folder.
    AfterWrite,
    /// Progress, control, or reconciliation of a move or archive at its source.
    Follow,
    /// Look for a move this computer started, regardless of the current holder.
    FindLocalMove,
}

/// A captured source, not the current holder. For a paired source the caller
/// supplies the member id, paired fingerprint and computer link generation
/// together. The agent binding (which guards the dialog's reads) is separate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source<P> {
    Local,
    Paired(P),
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination<P> {
    Holder,
    Origin(P),
    Here,
    Nowhere,
}

/// Transport permission is not a route. Follow-up calls use only the captured
/// source; a missing source must not fall through to the current holder.
pub fn destination<P>(op: Op, purpose: Purpose, source: Source<P>) -> Destination<P> {
    match target(op, purpose) {
        Target::Holder => Destination::Holder,
        Target::Here => Destination::Here,
        Target::Nowhere => Destination::Nowhere,
        Target::Origin => match source {
            Source::Local => Destination::Here,
            Source::Paired(peer) => Destination::Origin(peer),
            Source::Missing => Destination::Nowhere,
        },
    }
}

pub(super) enum Target {
    Holder,
    Origin,
    Here,
    Nowhere,
}

pub(super) fn target(op: Op, purpose: Purpose) -> Target {
    use Op::*;
    use Purpose::*;
    use Target::*;

    match (op, purpose) {
        (AgentRename | AgentSetAvatar | ProjectGetPack | AgentDispose, Current)
        | (AgentMoves, FindLocalMove) => Here,
        (
            AgentMove
            | AgentArchiveTargets
            | AgentArchive
            | ProjectResolve
            | ProjectRemoveRoot
            | ProjectAddRoot
            | CoreFolderBrowse
            | CoreAgentDetails
            | CoreAgentConfiguration
            | CoreAgentConfigurationWatch
            | CoreAgentConfigure
            | CoreAgentSetSupervisor
            | CoreAgentSwitchHarness
            | CoreAgentSwitchHarnessCancel
            | CoreAgentSwitchStatus
            | CoreAgentSwitchStatusWatch
            | CoreAgentSwitchTargets
            | CoreRunnerHeadSetModel
            | CoreRunnerHeadModelChangeCosts
            | RoutingHeadChoices
            | CoreAgentPersonaChoices
            | CoreAgentSetPurpose
            | CoreAgentSetPersona,
            Current,
        )
        | (ProjectsEnumerate | CoreAgentOpenWork | AgentMoves, BeforeWrite) => Holder,
        (ProjectsEnumerate | CoreAgentOpenWork, AfterWrite)
        | (
            AgentMoves | AgentMoveStatus | AgentMoveAbort | AgentArchiveStatus | AgentArchiveWatch
            | AgentArchiveCancel,
            Follow,
        ) => Origin,
        _ => Nowhere,
    }
}
