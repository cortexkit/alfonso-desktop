//! Tests of `crate::wire::conn::reach::routes` that need a page: its words, rows or controls.

use crate::panes::details_dialog::destinations::Destination;
use crate::panes::details_dialog::destinations::Purpose;
use crate::panes::details_dialog::destinations::Source;
use crate::panes::details_dialog::destinations::destination;
use crate::wire::Op;
use crate::wire::conn::paired_module;
use crate::wire::conn::reach_table::OPS;

#[test]
fn one_details_destination_per_operation_purpose_and_source() {
    use Destination::*;
    use Op::*;
    use Purpose::*;

    // The member, fingerprint and generation are captured on start. A
    // handover changes the holder, not the paired destination in this value.
    let captured = ("source-member", "source-fingerprint", 7_u64);
    let peers = [Source::Local, Source::Paired(captured), Source::Missing];
    let purposes = [Current, BeforeWrite, AfterWrite, Follow, FindLocalMove];
    let on_holder = [Holder; 3];
    let at_origin = [Here, Origin(captured), Nowhere];
    let rows: &[(Purpose, &[Op], [_; 3])] = &[
        (
            Current,
            &[
                AgentMove,
                AgentArchiveTargets,
                AgentArchive,
                ProjectResolve,
                ProjectRemoveRoot,
                ProjectAddRoot,
                CoreFolderBrowse,
                CoreAgentDetails,
                CoreAgentConfiguration,
                CoreAgentConfigurationWatch,
                CoreAgentConfigure,
                CoreAgentSetSupervisor,
                CoreAgentSwitchHarness,
                CoreAgentSwitchHarnessCancel,
                CoreAgentSwitchStatus,
                CoreAgentSwitchStatusWatch,
                CoreAgentSwitchTargets,
                CoreRunnerHeadSetModel,
                CoreRunnerHeadModelChangeCosts,
                RoutingHeadChoices,
                CoreAgentPersonaChoices,
                CoreAgentSetPurpose,
                CoreAgentSetPersona,
            ],
            on_holder,
        ),
        (
            BeforeWrite,
            &[AgentMoves, ProjectsEnumerate, CoreAgentOpenWork],
            on_holder,
        ),
        (
            AfterWrite,
            &[ProjectsEnumerate, CoreAgentOpenWork],
            at_origin,
        ),
        (
            Follow,
            &[
                AgentMoves,
                AgentMoveStatus,
                AgentMoveAbort,
                AgentArchiveStatus,
                AgentArchiveWatch,
                AgentArchiveCancel,
            ],
            at_origin,
        ),
        (
            Current,
            &[AgentRename, AgentSetAvatar, ProjectGetPack, AgentDispose],
            [Here; 3],
        ),
        (FindLocalMove, &[AgentMoves], [Here; 3]),
        (
            Current,
            &[ArchiveList, ArchiveRead, ArchiveTicket, AgentRestore],
            [Nowhere; 3],
        ),
    ];

    for &op in OPS {
        for purpose in purposes {
            let mut matching = rows
                .iter()
                .filter(|(p, ops, _)| *p == purpose && ops.contains(&op));
            let expected = matching
                .next()
                .map_or([Nowhere; 3], |(_, _, destinations)| *destinations);
            assert!(
                matching.next().is_none(),
                "duplicate row for {op:?}, {purpose:?}"
            );
            for (source, expected) in peers.into_iter().zip(expected) {
                let actual = destination(op, purpose, source);
                assert_eq!(actual, expected, "{op:?}, {purpose:?}, {source:?}");
                if matches!(actual, Holder | Origin(_)) {
                    assert!(
                        paired_module(op).is_ok(),
                        "{op:?} cannot use the paired link"
                    );
                }
            }
        }
    }
}
