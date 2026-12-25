use super::*;
use RejectionReason::*;

macro_rules! reason {
    ($name:ident, $code:expr, $write:expr, $line:literal) => {
        #[test]
        fn $name() {
            assert_eq!(reason_line(&$code, $write), $line);
        }
    };
}
reason!(
    a_terminal_room_has_closed,
    Terminal,
    Write::Other,
    "The room has closed."
);
reason!(
    an_unknown_member_no_longer_belongs,
    UnknownMember,
    Write::Other,
    "You're no longer in this room."
);
reason!(
    a_forbidden_action_needs_permission,
    Forbidden,
    Write::Other,
    "You don't have permission to do that here."
);
reason!(
    an_invalid_room_state_cannot_take_the_write,
    InvalidState,
    Write::Other,
    "The room can't take that right now."
);
reason!(
    an_invalid_reply_lost_its_target,
    InvalidRequest,
    Write::Post { reply: true },
    "The post it replies to is gone."
);
reason!(
    an_invalid_non_reply_has_no_more_specific_reason,
    InvalidRequest,
    Write::Post { reply: false },
    "This computer didn't accept it."
);
reason!(
    a_rate_limit_needs_a_pause,
    RateLimited,
    Write::Other,
    "You posted too fast. Wait a moment, then send it again."
);
reason!(
    a_stale_lease_lost_the_floor,
    StaleLease,
    Write::Other,
    "The floor moved to someone else first."
);
reason!(
    an_invitation_to_a_full_room_hits_the_limit,
    MemberLimit,
    Write::Invite,
    "The room is full."
);
reason!(
    joining_a_full_room_hits_the_limit,
    MemberLimit,
    Write::Join,
    "The room is full."
);
reason!(
    a_new_room_can_have_an_invalid_limit,
    MemberLimit,
    Write::Create,
    "The member limit isn't valid for this room."
);
reason!(
    a_meeting_leave_can_prevent_it_continuing,
    Validation,
    Write::Leave { meeting: true },
    "That would leave the meeting unable to continue."
);
reason!(
    a_channel_leave_has_no_meeting_quorum,
    Validation,
    Write::Leave { meeting: false },
    "This computer didn't accept it."
);
reason!(
    a_driver_cap_can_clear_shortly,
    DriverCapExceeded,
    Write::Other,
    "Try again shortly."
);
reason!(
    the_wrong_kind_does_not_match_the_room,
    WrongKind,
    Write::Other,
    "That doesn't match this kind of room."
);
reason!(
    a_large_post_is_too_long,
    PayloadTooLarge,
    Write::Other,
    "The message is too long."
);
reason!(
    a_missing_room_no_longer_exists,
    NotFound,
    Write::Other,
    "The room no longer exists."
);
reason!(
    a_repair_can_drop_a_write,
    RoomRepaired,
    Write::Other,
    "Dropped when the room was repaired. Send it again if you still want it."
);
reason!(
    an_existing_item_has_different_settings,
    AlreadyExists,
    Write::Other,
    "It already exists with different settings."
);
reason!(
    an_unknown_code_never_becomes_the_line,
    Other("a new code".into()),
    Write::Other,
    "This computer didn't accept it."
);

#[test]
fn editing_keeps_a_draft_and_puts_the_refused_post_after_it() {
    assert_eq!(edit_text("", "post"), "post");
    assert_eq!(edit_text("draft", "post"), "draft\npost");
}

#[test]
fn repair_needs_a_question_about_the_same_room() {
    let mut question = RepairQuestion::default();
    assert!(question.operation("here").is_none());
    question.ask("here");
    assert!(question.operation("there").is_none());
    let operation = question.operation("here").unwrap();
    assert_eq!(operation.kind, "rooms.repair");
    assert_eq!(operation.target, "here");
    question.cancel();
    assert!(question.operation("here").is_none());
}

// A press reviewed one asking of the question; the question asked again,
// even about the same room after Cancel, is another asking.
#[test]
fn each_asking_of_the_repair_question_is_its_own_even_for_the_same_room() {
    let mut question = RepairQuestion::default();
    assert_eq!(question.asking("here"), None);
    question.ask("here");
    let first = question.asking("here").unwrap();
    assert_eq!(question.asking("there"), None);
    question.cancel();
    assert_eq!(question.asking("here"), None);
    question.ask("here");
    let second = question.asking("here").unwrap();
    assert_ne!(first, second);
    question.ask("here");
    assert_ne!(question.asking("here"), Some(second));
}

// A refused creation's Dismiss holds for the creation still listed with
// the status drawn, not for one whose status changed or that is being
// put away.
#[test]
fn a_creation_is_offered_only_while_listed_with_the_status_drawn() {
    let creation = PendingCreation {
        room_id: "new".into(),
        event_id: "made".into(),
        title: "New room".into(),
        kind: "channel".into(),
        state: WriteState::Rejected(AlreadyExists),
        send_id: Some("create".into()),
        waiting: None,
    };
    let rooms = Rooms::default();
    let mut creations = Creations::default();
    creations.observe(&rooms, vec![creation.clone()]);
    let mut dismissals = Dismissals::default();
    let status = creation_delivery(&creation, false, &dismissals).unwrap();
    let offered = |dismissals: &Dismissals, status: &Delivery| {
        offered_creation(&creations, &rooms, false, dismissals, status).cloned()
    };
    assert_eq!(offered(&dismissals, &status), Some(creation));
    let changed = Delivery {
        reason: Some(reason_line(&Forbidden, Write::Create)),
        ..status.clone()
    };
    assert_eq!(offered(&dismissals, &changed), None);
    assert!(dismissals.begin(status.dismiss.as_ref().unwrap()));
    assert_eq!(offered(&dismissals, &status), None);
}

#[test]
fn an_unnamed_invitee_and_a_refused_leave_each_show_a_status_and_a_reason() {
    let dismissals = Dismissals::default();
    let invite = membership_delivery(
        &PendingWriteKind::Invite(None),
        (&WriteState::Rejected(Terminal), true),
        "here",
        false,
        &[],
        Some("invite"),
        &dismissals,
    )
    .unwrap();
    assert_eq!(invite.line, "The Fonso couldn't be added.");
    assert_eq!(invite.reason, Some("The room has closed."));
    let leave = membership_delivery(
        &PendingWriteKind::Leave,
        (&WriteState::Rejected(Validation), true),
        "here",
        true,
        &[],
        Some("leave"),
        &dismissals,
    )
    .unwrap();
    assert_eq!(leave.line, "Couldn't leave the room.");
    assert_eq!(
        leave.reason,
        Some("That would leave the meeting unable to continue.")
    );
}
