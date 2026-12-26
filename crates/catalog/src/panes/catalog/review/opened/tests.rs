use super::{
    Act, Answering, ApprovalEnding, ApprovalStage, Code, Ending, Leave, Noun, Opened, Operation,
    Stage, State, words,
};

#[test]
fn approve_here_codes_have_only_generic_install_and_update_endings() {
    for code in [
        Code::ApprovalNotNeeded,
        Code::CallerForbidden { local_only: true },
        Code::CallerForbidden { local_only: false },
        Code::OperatorDeclined,
        Code::OperatorPresenceUnavailable,
        Code::InvalidParams,
    ] {
        let review = Ending::of_code(&code, Answering::Review);
        assert_eq!(review, Ending::NotChecked(Vec::new()));
        assert_eq!(
            review.label(Noun::Skill),
            "Some packages couldn’t be checked."
        );
        assert_eq!(review.act(), Some(Act::ReviewAgain));

        let approval = Ending::of_code(&code, Answering::Approval);
        assert_eq!(approval, Ending::NotSaved(code.clone()));
        assert_eq!(approval.label(Noun::Skill), "Your choice wasn’t saved.");
        assert_eq!(approval.act(), Some(Act::ReviewAgain));
        assert_eq!(words::refused_because(&code), None);

        for operation in [Operation::Add, Operation::Update] {
            assert_eq!(review.aside(operation), None);
            assert_eq!(approval.aside(operation), None);
        }
    }
}

#[test]
fn local_approval_apply_and_status_endings_keep_the_post_press_heading() {
    use super::{Attempts, Inventory, Now, Opening, Refusal};
    let opening = Opening {
        operation: Operation::ApproveHere,
        route: "here".into(),
        package: "@example/skill".into(),
        version: "1.0.0".into(),
        id: 1,
    };
    let attempts = Attempts::default();
    let now = Now {
        origin: None,
        connection: Some(1),
        inventory: Inventory {
            current: false,
            answer: None,
            revision: 1,
        },
    };
    for (state, reason, label, action) in [
        (
            State::Refused(Refusal::Code(Code::ReviewChanged)),
            ApprovalEnding::Changed,
            "This review is out of date.",
            None,
        ),
        (
            State::StatusRefused(Code::ReviewReplaced),
            ApprovalEnding::Changed,
            "This review is out of date.",
            None,
        ),
        (
            State::NotSent,
            ApprovalEnding::NotSent,
            "Approval wasn’t sent.",
            Some(Act::ReviewAgain),
        ),
        (
            State::StatusRefused(Code::OperatorPresenceUnavailable),
            ApprovalEnding::Refused(Code::OperatorPresenceUnavailable),
            "This computer couldn’t ask you to verify it’s you.",
            None,
        ),
        (
            State::Refused(Refusal::Code(Code::OperatorDeclined)),
            ApprovalEnding::Refused(Code::OperatorDeclined),
            "Verifying it’s you didn’t complete on this computer.",
            None,
        ),
        (
            State::StatusRefused(Code::InvalidParams),
            ApprovalEnding::Refused(Code::InvalidParams),
            "This version couldn’t be approved.",
            None,
        ),
    ] {
        let mut opened = Opened::new(opening.clone(), Noun::Skill);
        opened.set(Stage::Attempt {
            key: "original-test-key".into(),
            reviewed: None,
        });
        assert!(
            opened
                .approval_ended(Some(state), &mut || panic!(
                    "a refusal cannot replace a local review"
                ))
                .is_none()
        );
        assert_eq!(
            opened.ending(),
            Some(&Ending::LocalApproval(ApprovalStage::AfterPress, reason))
        );
        let view = opened.view(&attempts, &now);
        let point = view.point.unwrap();
        assert_eq!(
            (
                view.heading.as_str(),
                point.label.as_str(),
                point.act,
                view.close
            ),
            ("Approval for this computer", label, action, "Close")
        );
        assert!(view.confirm.is_none() && !view.review);
        assert_eq!(opened.escape(), Leave::Dismiss);
        assert!(opened.again(&attempts).is_none());
    }
}
