use super::*;

const KINDS: &[AvatarKind] = &[
    AvatarKind {
        wire: "one",
        current_version: 12,
        label: "One",
    },
    AvatarKind {
        wire: "two",
        current_version: 5,
        label: "Two",
    },
];

fn bytes(byte: u8) -> impl FnOnce(&mut [u8]) -> io::Result<()> {
    move |buf| {
        assert_eq!(buf.len(), GENOME_BYTES);
        buf.fill(byte);
        Ok(())
    }
}

fn picker() -> AvatarPicker {
    AvatarPicker::new(
        Avatar {
            wire: "one".into(),
            version: 12,
            genome: vec![93; GENOME_BYTES].into(),
        },
        KINDS,
        |_| panic!("a supported avatar already has bytes"),
    )
    .unwrap()
}

#[test]
fn details_avatar_type_changes_only_the_type_and_its_version() {
    let mut picker = picker();
    assert!(!picker.enabled());
    let genome = Arc::clone(&picker.candidate().genome);
    assert!(picker.pick(1));
    assert_eq!(
        (&*picker.candidate().wire, picker.candidate().version),
        ("two", 5)
    );
    assert!(
        picker.candidate().genome == genome,
        "changing type changed the genome"
    );
    assert!(
        picker.earlier().is_empty(),
        "a type choice is not another individual"
    );
    assert!(picker.enabled());
    assert!(picker.pick(0));
    assert!(
        !picker.enabled(),
        "the present avatar cannot be sent back unchanged"
    );
}

#[test]
fn details_avatar_randomize_keeps_type_and_earlier_restores_both_fields() {
    let mut picker = picker();
    for byte in 0..7 {
        assert!(picker.randomize(bytes(byte)).unwrap());
        assert_eq!(
            (&*picker.candidate().wire, picker.candidate().version),
            ("one", 12)
        );
    }
    assert_eq!(
        picker
            .earlier()
            .iter()
            .map(|one| one.genome[0])
            .collect::<Vec<_>>(),
        [5, 4, 3, 2, 1]
    );
    assert!(picker.pick(1));
    assert!(picker.randomize(bytes(20)).unwrap());
    assert_eq!(
        (&*picker.candidate().wire, picker.candidate().version),
        ("two", 5)
    );
    assert!(picker.candidate().genome.iter().all(|byte| *byte == 20));
    assert!(picker.recall(1));
    assert_eq!(
        (&*picker.candidate().wire, picker.candidate().version),
        ("one", 12)
    );
    assert!(picker.candidate().genome.iter().all(|byte| *byte == 5));
    assert_eq!(
        picker
            .earlier()
            .iter()
            .map(|one| one.genome[0])
            .collect::<Vec<_>>(),
        [20, 6, 4, 3, 2]
    );
    assert_eq!(picker.earlier()[0].wire, "two");
}

#[test]
fn details_avatar_older_kind_shares_one_fresh_genome_until_a_type_is_picked() {
    let mut picker = AvatarPicker::new(
        Avatar {
            wire: "older".into(),
            version: 1,
            genome: vec![13; 1024].into(),
        },
        KINDS,
        bytes(17),
    )
    .unwrap();
    assert_eq!(picker.picked(), None);
    assert!(!picker.enabled());
    for at in 0..KINDS.len() {
        let tile = picker.tile(at).unwrap();
        assert_eq!(tile.genome.len(), GENOME_BYTES);
        assert!(tile.genome.iter().all(|byte| *byte == 17));
    }
    assert!(!picker.randomize(|_| panic!("pick a type first")).unwrap());
    assert!(picker.pick(1));
    assert!(picker.enabled());
    assert!(picker.candidate().genome.iter().all(|byte| *byte == 17));
}

#[test]
fn details_avatar_press_names_exactly_one_request_and_only_unanswered_reuses_it() {
    let mut picker = picker();
    assert!(
        picker
            .request("agent", || panic!("the present avatar cannot be sent"))
            .is_none()
    );
    picker.pick(1);
    let (operation, request) = picker.request("agent", || "first".into()).unwrap();
    assert_eq!(operation.kind, "agent.set_avatar");
    assert_eq!(operation.target, "agent");
    assert!(operation.choice.as_bytes() == request.body());
    let value: serde_json::Value = serde_json::from_slice(&request.body()).unwrap();
    assert_eq!(value["params"]["agentId"], "agent");
    assert_eq!(value["params"]["request_key"], "first");
    assert_eq!(value["params"]["type"], "two");
    assert_eq!(value["params"]["version"], 5);
    assert!(value["params"]["genome"] == "5d".repeat(GENOME_BYTES));

    picker.start(request.clone());
    assert!(!picker.enabled());
    assert!(picker.finish(&request, Err(Failure::Unanswered)).is_none());
    assert_eq!(picker.button(), TRY_AGAIN);
    let (_, retry) = picker
        .request("agent", || panic!("retry must keep its key"))
        .unwrap();
    assert!(retry == request);
    picker.pick(0);
    picker.pick(1);
    let (_, edited) = picker.request("agent", || "second".into()).unwrap();
    assert!(
        edited != request,
        "editing back to an old candidate must start a new write"
    );
    picker.start(edited.clone());
    assert!(
        picker
            .finish(&edited, Err(Failure::Refused("operator_declined".into())))
            .is_none()
    );
    let (_, declined) = picker.request("agent", || "third".into()).unwrap();
    assert!(declined != edited, "a known refusal must not keep its key");
}

#[test]
fn details_avatar_refusals_use_the_dialogs_words() {
    for (code, sentence) in [
        (
            "operator_declined",
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed.",
        ),
        (
            "operator_presence_unavailable",
            crate::wire::projects::presence_words("operator_presence_unavailable").unwrap(),
        ),
        (
            "operator_confirmation_busy",
            "Verify it\u{2019}s you is already open for something else. Answer it, then try again.",
        ),
        (
            "operator_approval_stale",
            "Something changed in the meantime. Check it and try again.",
        ),
        ("unknown_agent", "This Fonso couldn't be found."),
        ("gone", "This Fonso has already been retired."),
        ("invalid_request", "This avatar wasn't accepted."),
        (
            "direct_identity_write_not_admitted",
            "Fonsos and Projects on this computer can't change an avatar from the app yet.",
        ),
        (
            "new_code",
            "Fonsos and Projects refused the change, so nothing was changed.",
        ),
    ] {
        assert_eq!(
            avatar_refusal(&Failure::Refused(code.into())),
            sentence,
            "{code}"
        );
    }
    assert_eq!(
        avatar_refusal(&Failure::Unanswered),
        "The change may not have been made."
    );
}

#[test]
fn an_unsent_avatar_says_so_unless_an_earlier_one_may_have_arrived() {
    for (first, words) in [
        (Failure::Unsent, super::super::NOT_SENT),
        (Failure::Unanswered, super::super::UNANSWERED),
    ] {
        let mut picker = picker();
        picker.pick(1);
        let (_, sent) = picker.request("agent", || "first".into()).unwrap();
        for failure in [first, Failure::Unsent] {
            let (_, request) = picker.request("agent", || "another".into()).unwrap();
            let request = if picker.note().is_none() {
                sent.clone()
            } else {
                assert_eq!(request, sent, "the same request goes again");
                request
            };
            picker.start(request.clone());
            assert!(picker.finish(&request, Err(failure)).is_none());
            assert_eq!(picker.note(), Some(words));
            assert_eq!(picker.button(), TRY_AGAIN);
        }
    }
}
