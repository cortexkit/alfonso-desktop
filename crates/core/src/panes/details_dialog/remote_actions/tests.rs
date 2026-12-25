use super::*;
use crate::wire::agent_details::{WorkItem, WorkKind};

use Action::*;
use Catalog::*;
use Op::*;

const MOVE: &[Op] = &[
    AgentArchiveTargets,
    AgentMove,
    AgentMoves,
    AgentMoveStatus,
    AgentMoveAbort,
];
const ARCHIVE: &[Op] = &[
    AgentArchiveTargets,
    AgentArchive,
    AgentArchiveStatus,
    AgentArchiveWatch,
    AgentArchiveCancel,
    CoreAgentOpenWork,
];
const REMOVE: &[Op] = &[
    ProjectsEnumerate,
    ProjectResolve,
    ProjectRemoveRoot,
    CoreAgentDetails,
];
const ADD: &[Op] = &[ProjectsEnumerate, CoreFolderBrowse, ProjectAddRoot];
const WORK: &[Op] = &[CoreAgentOpenWork];
const STOP: &[Op] = &[AgentMoveAbort];
const CANCEL: &[Op] = &[AgentArchiveCancel];
const PERSONA: &[Op] = &[CoreAgentPersonaChoices, CoreAgentSetPersona];

const ROWS: &[(Action, Catalog, &[Op], bool)] = &[
    (OpenMove, Holder, MOVE, true),
    (ConfirmMove, Holder, MOVE, true),
    (Stop, Origin, STOP, true),
    (TryAgain, Origin, STOP, true),
    (OpenArchive, Holder, ARCHIVE, true),
    (ConfirmArchive, Holder, ARCHIVE, true),
    (Cancel, Origin, CANCEL, true),
    (ArchiveInstead, Holder, ARCHIVE, true),
    (OpenRetire, Holder, WORK, false),
    (RetireHold, Holder, WORK, false),
    (Remove, Holder, REMOVE, true),
    (AddFolder, Holder, ADD, true),
    (
        CheckAgain(Check::Targets),
        Holder,
        &[AgentArchiveTargets],
        false,
    ),
    (CheckAgain(Check::WorkPreview), Holder, WORK, false),
    (
        CheckAgain(Check::Folders),
        Holder,
        &[ProjectsEnumerate],
        false,
    ),
    (
        CheckAgain(Check::WorkingFolder),
        Holder,
        &[CoreAgentDetails],
        false,
    ),
    (CheckAgain(Check::Resolve), Holder, &[ProjectResolve], false),
    (CheckAgain(Check::Cleanup), Origin, WORK, false),
    (
        CheckAgain(Check::FolderRefresh),
        Origin,
        &[ProjectsEnumerate],
        false,
    ),
    (
        CheckAgain(Check::Browse),
        Holder,
        &[CoreFolderBrowse],
        false,
    ),
    // A paired holder's purpose and persona changes need no approval here:
    // they pass the input gate as Reports to's change does. The persona's
    // needs the holder's list of personas as well as the change.
    (ChangePurpose, Holder, &[CoreAgentSetPurpose], false),
    (ChangePersona, Holder, PERSONA, false),
];

const READY: Control = Control::Button { enabled: true };
const DISABLED: Control = Control::Button { enabled: false };

fn away() -> Away<'static> {
    Away::new(Some("Workshop"), false)
}

fn ready_link() -> Link<'static> {
    Link {
        waiting: false,
        approval: Approval::Ready,
        offer: &|_| Offer::Shared,
    }
}

fn ready_reads<'a>(target: &'a Target, work: &'a OpenWork) -> Reads<'a> {
    Reads {
        target: Some(target),
        no_source_move: true,
        stoppable: true,
        abort_stuck: true,
        protection: Some(TargetProtection::AccountKeys),
        work: Some(work),
        archive_cancellable: true,
        removable_root: true,
        addable_folder: true,
    }
}

fn empty_work() -> OpenWork {
    OpenWork {
        total: 0,
        open_work: Vec::new(),
    }
}

fn target(can_take: bool) -> Target {
    Target {
        box_id: "target".into(),
        can_take,
        name: None,
        record_written_at: None,
        reasons: Vec::new(),
    }
}

fn known_absent(action: Action) -> Control {
    match action {
        OpenMove => Control::Nothing,
        OpenArchive => Control::There("Archive it on Workshop".into()),
        OpenRetire => Control::There("Retire it on Workshop".into()),
        Remove => Control::There("Change these on Workshop".into()),
        // The words the Purpose and Persona rows have always shown for an
        // Alfonso on another computer.
        ChangePurpose | ChangePersona => Control::There("Change this on Workshop".into()),
        _ => DISABLED,
    }
}

#[test]
fn every_paired_action_uses_its_own_catalog_offers_and_approval() {
    let target = target(true);
    let work = empty_work();
    for &(action, catalog, ops, needs_approval) in ROWS {
        assert_eq!(
            action.requirements(),
            Some(Requirements {
                catalog,
                offers: ops,
                approval: needs_approval
            }),
            "{action:?}"
        );
        for &affected in ops {
            for waiting in [false, true] {
                for approval in [Approval::Ready, Approval::Missing, Approval::Unknown] {
                    for offer in [Offer::Shared, Offer::Absent, Offer::Unknown] {
                        let selected = |op| if op == affected { offer } else { Offer::Shared };
                        let selected = Link {
                            waiting,
                            approval,
                            offer: &selected,
                        };
                        let other = Link {
                            waiting: true,
                            approval: Approval::Missing,
                            offer: &|_| Offer::Absent,
                        };
                        let (holder, origin) = match catalog {
                            Holder => (selected, other),
                            Origin => (other, selected),
                        };
                        let inputs = Inputs {
                            holder,
                            origin,
                            reads: ready_reads(&target, &work),
                            conflict: Conflict::Clear,
                        };
                        let expected = match (waiting, approval, offer) {
                            (true, _, _) | (_, _, Offer::Unknown) => DISABLED,
                            (_, _, Offer::Absent) => known_absent(action),
                            (_, Approval::Ready, _) => READY,
                            _ if needs_approval => DISABLED,
                            _ => READY,
                        };
                        assert_eq!(
                            control(action, &away(), &inputs),
                            expected,
                            "{action:?}, {affected:?}, {waiting}, {offer:?}, {approval:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn only_the_action_that_needs_a_missing_or_invalid_read_is_blocked() {
    let take = target(true);
    let cannot_take = target(false);
    let work = empty_work();
    let ready = ready_reads(&take, &work);
    let not_ready: &[(Reads<'_>, &[Action])] = &[
        (
            Reads::default(),
            &[
                ConfirmMove,
                Stop,
                TryAgain,
                ConfirmArchive,
                Cancel,
                ArchiveInstead,
                RetireHold,
                Remove,
                AddFolder,
            ],
        ),
        (
            Reads {
                target: None,
                ..ready
            },
            &[ConfirmMove],
        ),
        (
            Reads {
                target: Some(&cannot_take),
                ..ready
            },
            &[ConfirmMove],
        ),
        (
            Reads {
                no_source_move: false,
                ..ready
            },
            &[ConfirmMove],
        ),
        (
            Reads {
                stoppable: false,
                ..ready
            },
            &[Stop],
        ),
        (
            Reads {
                abort_stuck: false,
                ..ready
            },
            &[TryAgain],
        ),
        (
            Reads {
                archive_cancellable: false,
                ..ready
            },
            &[Cancel],
        ),
        (
            Reads {
                removable_root: false,
                ..ready
            },
            &[Remove],
        ),
        (
            Reads {
                addable_folder: false,
                ..ready
            },
            &[AddFolder],
        ),
        (
            Reads {
                work: None,
                ..ready
            },
            &[ConfirmArchive, ArchiveInstead, RetireHold],
        ),
    ];
    for &(reads, blocked) in not_ready {
        let inputs = Inputs {
            holder: ready_link(),
            origin: ready_link(),
            reads,
            conflict: Conflict::Clear,
        };
        for &(action, ..) in ROWS {
            let expected = if blocked.contains(&action) {
                DISABLED
            } else {
                READY
            };
            assert_eq!(
                control(action, &away(), &inputs),
                expected,
                "{action:?}, blocked: {blocked:?}"
            );
        }
    }
}

#[test]
fn remote_archive_needs_account_keys_and_a_successful_empty_work_preview() {
    let take = target(true);
    let empty = empty_work();
    let counted = OpenWork {
        total: 1,
        open_work: Vec::new(),
    };
    let listed = OpenWork {
        total: 0,
        open_work: vec![WorkItem {
            id: "one".into(),
            kind: WorkKind::Worker,
            state: "open".into(),
            title: "Open work".into(),
        }],
    };
    use TargetProtection::*;
    for protection in [
        None,
        Some(Missing),
        Some(Null),
        Some(Unknown),
        Some(PasswordRequired),
        Some(AccountKeys),
    ] {
        for (work, is_empty) in [
            (None, false),
            (Some(&counted), false),
            (Some(&listed), false),
            (Some(&empty), true),
        ] {
            let inputs = Inputs {
                holder: ready_link(),
                origin: ready_link(),
                conflict: Conflict::Clear,
                reads: Reads {
                    protection,
                    work,
                    ..ready_reads(&take, &empty)
                },
            };
            for action in [ConfirmArchive, ArchiveInstead] {
                assert_eq!(
                    control(action, &away(), &inputs).button(),
                    Some(is_empty && protection == Some(AccountKeys)),
                    "{action:?}, {protection:?}, {work:?}"
                );
            }
            assert_eq!(control(OpenArchive, &away(), &inputs), READY);
            assert_eq!(
                control(RetireHold, &away(), &inputs).button(),
                Some(work.is_some())
            );
        }
    }
}

#[test]
fn a_conflict_preserves_reads_and_follow_controls_of_the_operation_that_owns_it() {
    use Conflict::*;
    let take = target(true);
    let work = empty_work();
    for conflict in [OtherAttempt, OwnProgress, SameUnansweredRequest, Clear] {
        let inputs = Inputs {
            holder: ready_link(),
            origin: ready_link(),
            reads: ready_reads(&take, &work),
            conflict,
        };
        for &(action, ..) in ROWS {
            let enabled = match action {
                // Neither is held with the changes in flight.
                CheckAgain(_) | ChangePurpose | ChangePersona => true,
                Stop | TryAgain | Cancel => conflict != OtherAttempt,
                ConfirmMove | ConfirmArchive | RetireHold => {
                    matches!(conflict, Clear | SameUnansweredRequest)
                }
                _ => conflict == Clear,
            };
            assert_eq!(
                control(action, &away(), &inputs).button(),
                Some(enabled),
                "{action:?}, {conflict:?}"
            );
        }
    }
}

#[test]
fn locks_distinguish_pairs_agents_and_exact_project_roots_and_survive_uncertainty() {
    let pair = |pairing_id: &str| Pair {
        member: "member".into(),
        fingerprint: "fingerprint".into(),
        pairing_id: Some(pairing_id.into()),
    };
    let agent = |pairing_id, agent: &str| ConflictKey::Agent {
        origin: pair(pairing_id),
        agent: agent.into(),
    };
    let root = |pairing_id, project: &str, root: &str| ConflictKey::Root {
        holder: pair(pairing_id),
        project: project.into(),
        root: root.into(),
    };
    let agent_key = agent("old", "one");
    let root_key = root("old", "project", "/Root");
    let active = std::collections::HashSet::from([agent_key, root_key]);
    assert!(active.contains(&agent("old", "one")));
    assert!(active.contains(&root("old", "project", "/Root")));
    for independent in [
        agent("old", "two"),
        agent("new", "one"),
        root("old", "other", "/Root"),
        root("old", "project", "/root"),
        root("new", "project", "/Root"),
    ] {
        assert!(!active.contains(&independent), "{independent:?}");
    }
    assert!(LockResult::Verdict.releases());
    assert!(LockResult::Unsent.releases());
    assert!(!LockResult::Uncertain.releases());
}

/// The presses that send a change a paired computer confirms with the
/// person wait for its presence request; opening a confirmation, a check
/// and a retirement through this computer's registry don't.
#[test]
fn only_changes_that_need_approval_wait_for_a_presence_request() {
    let all = [
        OpenMove,
        ConfirmMove,
        Stop,
        TryAgain,
        OpenArchive,
        ConfirmArchive,
        Cancel,
        ArchiveInstead,
        OpenRetire,
        RetireHold,
        Remove,
        AddFolder,
        CheckAgain(Check::Targets),
        CheckAgain(Check::Cleanup),
        ChangePurpose,
        ChangePersona,
    ];
    let waits: Vec<Action> = all.into_iter().filter(|a| a.asks_presence()).collect();
    assert_eq!(
        waits,
        [
            ConfirmMove,
            Stop,
            TryAgain,
            ConfirmArchive,
            Cancel,
            ArchiveInstead,
            Remove,
            AddFolder
        ]
    );
    for action in waits {
        assert!(
            action
                .requirements()
                .is_some_and(|required| required.approval),
            "{action:?} waits without needing approvals"
        );
    }
    assert!(!RetireHold.requirements().unwrap().approval);
}

/// The Persona row's Change… for a paired holder needs both the holder's
/// list of personas and its change: either one known absent shows where the
/// change is made instead, and either one not known yet keeps it disabled.
/// Purpose's needs its change alone. A link that hasn't answered disables
/// both, whatever the offers say.
#[test]
fn purpose_and_persona_follow_the_holders_offers_with_the_old_words_when_absent() {
    let there = Control::There("Change this on Workshop".into());
    let work = empty_work();
    let take = target(true);
    let cases: &[(Action, Offer, Offer, Control)] = &[
        (ChangePersona, Offer::Shared, Offer::Shared, READY),
        (ChangePersona, Offer::Absent, Offer::Shared, there.clone()),
        (ChangePersona, Offer::Shared, Offer::Absent, there.clone()),
        (ChangePersona, Offer::Unknown, Offer::Shared, DISABLED),
        (ChangePersona, Offer::Shared, Offer::Unknown, DISABLED),
        (ChangePurpose, Offer::Absent, Offer::Shared, READY),
        (ChangePurpose, Offer::Shared, Offer::Absent, there.clone()),
        (ChangePurpose, Offer::Shared, Offer::Unknown, DISABLED),
    ];
    for (action, choices, change, expected) in cases {
        let changed = match action {
            ChangePurpose => CoreAgentSetPurpose,
            _ => CoreAgentSetPersona,
        };
        let offer = |op| match op {
            CoreAgentPersonaChoices => *choices,
            op if op == changed => *change,
            _ => Offer::Absent,
        };
        for waiting in [false, true] {
            let inputs = Inputs {
                holder: Link {
                    waiting,
                    approval: Approval::Missing,
                    offer: &offer,
                },
                origin: ready_link(),
                reads: ready_reads(&take, &work),
                conflict: Conflict::Clear,
            };
            let expected = if waiting { &DISABLED } else { expected };
            assert_eq!(
                &control(*action, &away(), &inputs),
                expected,
                "{action:?}, choices {choices:?}, change {change:?}, waiting {waiting}"
            );
        }
    }
}

mod shared;
