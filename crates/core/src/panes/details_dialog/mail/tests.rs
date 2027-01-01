use super::*;

fn computer(name: &str, here: bool) -> Computer {
    Computer {
        id: name.into(),
        name: name.into(),
        here,
    }
}

fn address(id: &str, email: &str, source: Source) -> Address {
    Address {
        id: id.into(),
        mailbox: Mailbox {
            address: email.into(),
            source,
            computer: computer("Birch", true),
        },
        account_name: None,
        owner: None,
        availability: Availability::Available,
    }
}

fn assignment(id: &str, state: Status) -> Assignment {
    Assignment {
        key: Revision {
            assignment_id: id.into(),
            revision: "first".into(),
        },
        mailbox: address(id, "billing@example.com", Source::Gmail).mailbox,
        state,
        rule: Rule::default(),
        last_checked: None,
        checks_less_often: false,
    }
}

#[test]
fn mail_picker_sorts_gmail_before_apple_mail_for_the_same_address_and_never_admits_dimmed_rows() {
    let mut apple = address("apple", "billing@example.com", Source::AppleMail);
    apple.availability = Availability::UseGmail;
    let mut other = address("studio", "studio@example.com", Source::AppleMail);
    other.mailbox.computer.here = false;
    let mut list = Addresses {
        rows: vec![
            other,
            apple,
            address("gmail", "billing@example.com", Source::Gmail),
        ],
        incomplete: vec![],
        not_yet: false,
    };
    list.sort();
    assert_eq!(
        list.matching("bIL")
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
        ["gmail", "apple"]
    );
    assert!(list.rows[0].selectable("Mira"));
    assert!(!list.rows[1].selectable("Mira"));
    assert!(!list.rows[2].selectable("Mira"));
    assert_eq!(
        list.rows[2]
            .picker("mira", "Mira", "Studio")
            .reason
            .as_deref(),
        Some("Mira works on Studio. This mail is only in Mail on Birch.")
    );
}

#[test]
fn mail_chips_keep_spelling_except_for_display_names_and_deduplicate_only_case() {
    let mut draft = Draft::default();
    draft.add(Field::From);
    draft.typed("\"Moreau, Ada\" <Ada@example.org>, ada@EXAMPLE.ORG\nada+tag@example.org, a.da@example.org, wrong@, bo@example.net", Limits::default());
    assert_eq!(
        draft.from.as_deref().unwrap(),
        [
            "Ada@example.org",
            "ada+tag@example.org",
            "a.da@example.org",
            "bo@example.net"
        ]
    );
    assert_eq!(draft.typed_from, "wrong@");
    assert!(draft.rule(Limits::default()).is_none());
    for bad in [
        "*@example.org",
        "a@b@c",
        "Ada ada@example.org",
        "ada@ex\u{e4}mple.org",
    ] {
        draft.typed(bad, Limits::default());
        draft.make_chips(Limits::default());
        assert_eq!(draft.typed_from, bad);
    }
    draft.typed(&format!("{}@b", "a".repeat(99)), Limits::default());
    draft.make_chips(Limits::default());
    assert_eq!(draft.typed_from.len(), 101);
}

#[test]
fn mail_matches_each_literal_subject_and_whole_from_independently() {
    let mut rule = Rule {
        from: vec!["ada@example.org".into()],
        subject: Some("factura".into()),
    };
    assert!(rule.applies("ADA@example.org", "Re: FACTURA"));
    assert!(!rule.applies("Ada <ada@example.org>", "Re: FACTURA"));
    assert!(!rule.applies("ada+tag@example.org", "Re: FACTURA"));
    assert!(!rule.applies("ada@example.org", "Another email in the same conversation"));
    rule.subject = Some("café + 2".into());
    assert!(rule.applies("ada@example.org", "RE: CAFE\u{301} + 2"));
    assert!(!rule.applies("ada@example.org", "RE: cafe + 2"));
    assert!(!rule.applies("ada@example.org", "RE: café  2"));
}

#[test]
fn mail_limit_lines_are_distinct_from_the_rules_of_already_active_addresses() {
    let limit = Limit {
        active: true,
        waiting: vec![Waiting {
            computer: computer("Oak", false),
            for_what: WaitingFor::Off,
        }],
        ..Limit::default()
    };
    assert_eq!(
        limit.banner("Mira").unwrap(),
        "Oak is off. Until it confirms the limit, Mira could still read whole mailboxes there."
    );
    let clock = Clock {
        now: 0,
        zone: crate::clock::Zone::Utc,
    };
    assert_eq!(
        assignment("a", Status::Pending)
            .row("Mira", &limit, clock)
            .line,
        "Pending. Turn on Oak to finish."
    );
    assert_eq!(
        assignment("b", Status::Ok).row("Mira", &limit, clock).line,
        "All new mail"
    );
    assert_eq!(
        assignment("c", Status::Unknown)
            .row("Mira", &limit, clock)
            .line,
        UNKNOWN
    );
}

#[test]
fn mail_refresh_keeps_the_order_when_sources_reorder_rows() {
    let held = Overview {
        assignments: vec![
            assignment("a", Status::Ok),
            assignment("b", Status::MailClosed),
        ],
        ..Overview::default()
    };
    let next = Overview {
        assignments: vec![
            assignment("b", Status::Starting),
            assignment("c", Status::Unknown),
            assignment("a", Status::Ok),
        ],
        ..Overview::default()
    };
    let got = held.refresh(next);
    assert_eq!(got.assignments[0], held.assignments[0]);
    assert_eq!(got.assignments[1].key, held.assignments[1].key);
    assert_eq!(got.assignments[1].state, Status::Starting);
    assert_eq!(got.assignments[2].key.assignment_id, "c");
}

#[test]
fn mail_sources_join_only_the_same_revision_and_keep_gaps_behind_other_problems() {
    let original = assignment("a", Status::Ok);
    let mut assigned = Read::Known(Assignments {
        rows: vec![SavedAssignment {
            key: original.key.clone(),
            mailbox: original.mailbox,
            rule: original.rule,
            pending: false,
        }],
        ..Assignments::default()
    });
    let mut sources = Sources::default();
    let missed = Status::Missed(Gap {
        id: "old-gap".into(),
        span: None,
    });
    let mut check = Check {
        key: original.key,
        last_checked: Some(5),
        checks_less_often: false,
        problems: vec![
            missed.clone(),
            Status::LimitReached { resumes: None },
            Status::ClockWrong,
            Status::TooOld,
        ],
    };
    let shown = |sources: &Sources, assigned: &Read<Assignments>| {
        sources.join(assigned, None).unwrap().assignments.remove(0)
    };
    assert_eq!(shown(&sources, &assigned).state, Status::Unknown);
    let load = |sources: &mut Sources, check: &Check| {
        sources.gmail.hold(Ok::<_, ()>(SourceRead {
            checks: vec![check.clone()],
            ..SourceRead::default()
        }));
    };
    for expected in [
        Status::TooOld,
        Status::ClockWrong,
        Status::LimitReached { resumes: None },
        missed,
    ] {
        load(&mut sources, &check);
        assert_eq!(shown(&sources, &assigned).state, expected);
        check.problems.pop();
    }
    sources.gmail.hold(Err::<_, ()>(()));
    let row = shown(&sources, &assigned);
    assert_eq!((row.state, row.last_checked), (Status::Unknown, Some(5)));
    let Read::Known(rows) = &mut assigned else {
        panic!("the assignment read did not fail")
    };
    rows.rows[0].key.revision = "new".into();
    rows.rows[0].pending = true;
    load(&mut sources, &check);
    let row = shown(&sources, &assigned);
    assert_eq!((row.state, row.last_checked), (Status::Pending, None));
}

#[test]
fn a_list_shows_whether_a_change_was_made() {
    let saved = assignment("a", Status::Ok);
    let list = |rows: &[(&str, &str, bool)], limited: bool| Assignments {
        rows: rows
            .iter()
            .map(|(id, revision, subject)| SavedAssignment {
                key: Revision {
                    assignment_id: (*id).into(),
                    revision: (*revision).into(),
                },
                mailbox: saved.mailbox.clone(),
                rule: Rule {
                    subject: subject.then(|| "Invoice".into()),
                    ..saved.rule.clone()
                },
                pending: false,
            })
            .collect(),
        limit: Limit {
            active: limited,
            revision: "1".into(),
            waiting: vec![],
        },
        limits: Limits::default(),
    };
    let made = |change: Change, current: &Assignments| {
        Commit {
            review: ReviewKey {
                id: "review".into(),
                digest: "digest".into(),
            },
            request_id: "press".into(),
            change,
        }
        .stands_in(current)
    };
    let (none, old) = (list(&[], true), list(&[("a", "first", false)], true));
    let unassign = Change::Unassign {
        assignment: saved.key.clone(),
    };
    assert!(made(unassign.clone(), &none));
    assert!(!made(unassign, &old));

    let rule = Rule {
        subject: Some("Invoice".into()),
        ..saved.rule.clone()
    };
    let rules = Change::Rules {
        assignment: saved.key.clone(),
        rule: rule.clone(),
    };
    assert!(made(rules.clone(), &list(&[("a", "second", true)], true)));
    // Somebody else's change isn't this one.
    assert!(!made(rules.clone(), &list(&[("a", "second", false)], true)));
    assert!(!made(rules, &old));

    let assign = Change::Assign {
        address: saved.mailbox.address.clone(),
        rule,
    };
    assert!(made(assign.clone(), &list(&[("b", "first", true)], true)));
    assert!(!made(assign, &none));

    assert!(made(Change::LiftLimit, &list(&[], false)));
    assert!(!made(Change::LiftLimit, &none));
}

#[test]
fn mail_assignment_conflict_never_changes_typed_rules() {
    let saved = assignment("a", Status::Ok);
    let mut edit = Editing::new(Target::Existing(Box::new(saved.clone())));
    edit.draft.subject = Some("Invoice".into());
    let mut overview = Overview {
        assignments: vec![saved],
        ..Overview::default()
    };
    overview.assignments[0].key.revision = "new".into();
    assert_eq!(
        edit.target.changed(&overview, &Addresses::default()),
        Some(Conflict::AssignmentChanged)
    );
    overview.assignments.clear();
    assert_eq!(
        edit.target.changed(&overview, &Addresses::default()),
        Some(Conflict::Ended)
    );
    assert_eq!(edit.draft.subject.as_deref(), Some("Invoice"));
}

#[test]
fn mail_press_names_the_exact_prepared_review_and_current_facts() {
    let target = Target::New(Box::new(address("a", "billing@example.com", Source::Gmail)));
    let request = target.prepare("mira", Rule::default(), false).unwrap();
    let prepared = Prepared {
        key: ReviewKey {
            id: "review".into(),
            digest: "digest".into(),
        },
        expires_ms: 20,
        request: request.clone(),
        mailbox: Some(target.mailbox().clone()),
        previous_owner: None,
        affected_sources: vec![Source::Gmail],
        affected_computers: vec![computer("Birch", true)],
        limit: None,
        direction: Direction::Neither,
        verifies: true,
        wider_access: None,
    };
    let drawn = Review::take(prepared.clone(), &request, &target, Facts::default(), 1).unwrap();
    let exact = drawn
        .commit(&drawn, Facts::default(), 19, || "press".into())
        .unwrap();
    assert_eq!(
        exact,
        Commit {
            review: prepared.key,
            request_id: "press".into(),
            change: request.change.clone(),
        }
    );
    assert!(
        drawn
            .commit(&drawn, Facts::default(), 20, String::new)
            .is_none()
    );
    assert!(
        drawn
            .commit(
                &drawn,
                Facts {
                    addresses: 1,
                    overview: 0
                },
                19,
                String::new
            )
            .is_none()
    );
    let mut changed = drawn.clone();
    changed.prepared.verifies = false;
    assert!(
        changed
            .commit(&drawn, Facts::default(), 19, String::new)
            .is_none()
    );
    changed = drawn.clone();
    changed.visit = 2;
    assert!(
        changed
            .commit(&drawn, Facts::default(), 19, String::new)
            .is_none()
    );
}
#[test]
fn mail_too_old_explains_what_to_do_with_a_computer_you_no_longer_have() {
    assert_eq!(
        Refusal::TooOld(computer("Oak", false)).words(),
        "Update CortexKit on Oak to make this change. If you no longer have it, remove it under Computers."
    );
}
