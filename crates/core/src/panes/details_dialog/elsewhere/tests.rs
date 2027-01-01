use super::*;

const COMPUTER: &str = "vm-scratch";

fn there(waiting: bool) -> Away<'static> {
    Away::new(Some(COMPUTER), waiting)
}

#[test]
fn the_note_names_the_holding_computer_or_says_another() {
    assert_eq!(
        note("BAKERYTEST-B", &there(false)),
        "BAKERYTEST-B lives on vm-scratch. What you see is read from there. A change only \
         vm-scratch can make says so on its row."
    );
    for unnamed in [None, Some(""), Some("  ")] {
        let away = Away::new(unnamed, false);
        assert_eq!(away.computer(), "another computer");
        assert!(note("Ada", &away).starts_with("Ada lives on another computer."));
    }
}

#[test]
fn an_alfonso_on_this_computer_keeps_every_button() {
    for change in ALL {
        assert_eq!(
            control(change, None),
            Control::Button { enabled: true },
            "{change:?}"
        );
    }
}

const ALL: [Change; 10] = [
    Change::Rename,
    Change::Avatar,
    Change::Purpose,
    Change::Persona,
    Change::Harness,
    Change::ReportsTo,
    Change::Computer,
    Change::Folders,
    Change::Archive,
    Change::Retire,
];

#[test]
fn a_change_only_the_holding_computer_makes_says_so_in_its_buttons_place() {
    let away = there(false);
    let words = |change| match control(change, Some(&away)) {
        Control::There(words) => words,
        other => panic!("{change:?} drew {other:?}"),
    };
    assert_eq!(words(Change::Purpose), "Change this on vm-scratch");
    assert_eq!(words(Change::Persona), "Change this on vm-scratch");
    assert_eq!(words(Change::Folders), "Change these on vm-scratch");
    assert_eq!(words(Change::Archive), "Archive it on vm-scratch");
    assert_eq!(words(Change::Retire), "Retire it on vm-scratch");
    // The Computer row's value is the computer's name: no button, no words.
    assert_eq!(control(Change::Computer, Some(&away)), Control::Nothing);
    assert_eq!(control(Change::Computer, Some(&away)).button(), None);
}

#[test]
fn hub_changes_work_from_here_and_paired_ones_wait_for_the_link() {
    for waiting in [false, true] {
        let away = there(waiting);
        for change in [Change::Rename, Change::Avatar] {
            assert_eq!(control(change, Some(&away)).button(), Some(true));
        }
        for change in [Change::Harness, Change::ReportsTo] {
            assert_eq!(
                control(change, Some(&away)).button(),
                Some(!waiting),
                "{change:?} while waiting: {waiting}"
            );
        }
    }
}

#[test]
fn the_rows_words_name_the_computer_never_one_systems_check() {
    let away = there(false);
    let mut words = vec![
        note("Ada", &away),
        folders(&away),
        flows(&away),
        confirm_there(&away),
        confirming(&away),
    ];
    words.extend(
        ALL.into_iter()
            .filter_map(|change| match control(change, Some(&away)) {
                Control::There(words) => Some(words),
                _ => None,
            }),
    );
    for line in &words {
        assert!(line.contains(COMPUTER), "{line}");
        for system in ["Mac", "Windows", "Linux", "Touch ID", "password"] {
            assert!(!line.contains(system), "{line} names {system}");
        }
    }
    assert_eq!(folders(&away), "Its folders are on vm-scratch.");
    assert_eq!(
        confirming(&away),
        "Verify it\u{2019}s you on vm-scratch to continue."
    );
    assert!(confirm_there(&away).ends_with("not on this computer."));
}

#[test]
fn flows_say_what_a_read_the_holder_does_not_share_says() {
    assert_eq!(
        flows(&there(false)),
        "vm-scratch doesn\u{2019}t share this with this app yet."
    );
    assert_eq!(
        flows(&there(false)),
        crate::wire::not_shared(Some(COMPUTER))
    );
    assert_eq!(
        flows(&Away::new(None, false)),
        crate::wire::not_shared(None)
    );
}

#[test]
fn reads_and_changes_go_to_the_holder_the_hub_or_nowhere() {
    for op in [
        Op::CoreAgentDetails,
        Op::CoreAgentConfiguration,
        Op::CoreAgentConfigurationWatch,
        Op::CoreAgentConfigure,
        Op::CoreAgentSetSupervisor,
        Op::CoreAgentSwitchHarness,
        Op::CoreAgentSwitchHarnessCancel,
        Op::CoreAgentSwitchStatus,
        Op::CoreAgentSwitchStatusWatch,
        Op::CoreAgentSwitchTargets,
        Op::CoreRunnerHeadSetModel,
        Op::CoreRunnerHeadModelChangeCosts,
        Op::RoutingHeadChoices,
        // The holder offers an Alfonso's purpose and persona changes, and
        // the personas it may take, to a paired app.
        Op::CoreAgentPersonaChoices,
        Op::CoreAgentSetPersona,
        Op::CoreAgentSetPurpose,
        Op::CorePersonaSaveForAgent,
    ] {
        assert_eq!(route(op), Route::Holder, "{op:?}");
    }
    for op in [Op::AgentRename, Op::AgentSetAvatar, Op::ProjectGetPack] {
        assert_eq!(route(op), Route::Here, "{op:?}");
    }
    // A move this computer started is followed, and stopped, from here
    // after the other computer has taken the Alfonso; a new one isn't
    // started from here.
    for op in [Op::AgentMoves, Op::AgentMoveStatus, Op::AgentMoveAbort] {
        assert_eq!(route(op), Route::Here, "{op:?}");
    }
    // What the pairing doesn't offer, and what is this computer's own, is
    // never asked of this computer for an Alfonso on another. A hire goes
    // to the computer its form names, never to the one Details follows.
    for op in [
        Op::CoreAgentHire,
        Op::CoreChatHosts,
        Op::CoreSessionOpen,
        Op::CoreSessionList,
        Op::CoreSessionWatch,
        Op::CoreSessionDelete,
        Op::CoreSessionRename,
        Op::CoreSessionSetModel,
        Op::CoreSessionModelChangeCosts,
        Op::CoreSessionPersonas,
        Op::CoreSessionSetPersonas,
        Op::CorePersonaFlowsList,
        Op::BasalFlowOverview,
        Op::ProjectsEnumerate,
        Op::ProjectAddRoot,
        Op::CoreAgentOpenWork,
        Op::AgentDispose,
        Op::AgentArchive,
        Op::ArchiveList,
        Op::AgentMove,
        Op::AgentArchiveTargets,
        Op::CorePersonaList,
        Op::CorePersonaListWatch,
        Op::CorePersonaRequestStatus,
        Op::CorePersonaRead,
        Op::CorePersonaSave,
        Op::CorePersonaDelete,
        Op::CorePersonaPreview,
    ] {
        assert_eq!(route(op), Route::Nowhere, "{op:?}");
    }
}

#[test]
fn an_answer_lands_only_through_the_binding_it_was_read_through() {
    for op in [
        Op::CoreAgentConfiguration,
        Op::CoreAgentSwitchStatus,
        Op::CoreAgentSwitchTargets,
        Op::RoutingHeadChoices,
        Op::CoreAgentPersonaChoices,
        Op::ProjectsEnumerate,
        Op::BasalFlowOverview,
        Op::CoreAgentOpenWork,
        Op::AgentArchiveTargets,
    ] {
        assert!(bound_read(op), "{op:?}");
    }
    for op in [
        Op::AgentMoves,
        Op::AgentMoveStatus,
        Op::ProjectGetPack,
        Op::BasalFlowTemplates,
        Op::ArchiveList,
    ] {
        assert!(!bound_read(op), "{op:?}");
    }
}
