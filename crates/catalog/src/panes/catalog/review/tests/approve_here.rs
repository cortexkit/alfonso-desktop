use super::*;
use crate::wire::projects::kinds::{Answer, Installed, installed_reply};
use crate::wire::projects::review::{PackageRef, Refusal, status_reply};

const PERSONA: &str = "@example/persona-cto";
const SECOND: &str = "@example/persona-second-root";
const FLOW: &str = "@example/flow-board-tidy";
const SKILL: &str = "@example/hello-skill";
const X: &str = "@example/bridge";
const Y: &str = "@example/other-bridge";
const REVIEW: &str = "approve-here.json";
const ROOT_CASE: &str = "phone-prepare";
const SKILL_CASE: &str = "prepare-before-selection-change";

fn origin(connection: u64, computer: Option<&str>) -> AttemptOrigin {
    AttemptOrigin {
        connection,
        epoch: 1,
        service: Some(ServiceContinuity {
            incarnation: "projects-test".into(),
            watch: 1,
        }),
        computer: computer.map(str::to_owned),
    }
}

fn studio() -> &'static AttemptOrigin {
    static STUDIO: std::sync::OnceLock<AttemptOrigin> = std::sync::OnceLock::new();
    STUDIO.get_or_init(|| origin(1, Some("studio-id")))
}

fn release(name: &str, version: &str) -> PackageRef {
    PackageRef {
        package: name.into(),
        version: version.into(),
    }
}

fn v1(name: &str) -> PackageRef {
    release(name, "1.0.0")
}

fn acts_on(subject: &PackageRef) -> Opening {
    Opening {
        route: ROUTE.into(),
        operation: Operation::ApproveHere,
        package: subject.package.clone(),
        version: subject.version.clone(),
        id: OPENING,
    }
}

fn read_installed(value: &Value) -> Answer<Vec<Installed>> {
    Answer::Read(installed_reply(&serde_json::to_vec(value).unwrap()).unwrap())
}

fn inventory(answer: &Answer<Vec<Installed>>) -> Inventory<'_> {
    Inventory {
        answer: Some(answer),
        current: true,
        revision: 1,
    }
}

fn installed(name: &str, kind: &str, marked: bool, parents: Option<&[&str]>) -> Value {
    let mut row = json!({
        "name": name, "version": "1.0.0", "kind": kind, "pinned": true,
        "here": "unknown", "publisher": {"scope": "@example"},
        "used_by": {"agents": [], "projects": []}
    });
    if marked {
        row["approval_here"] = json!("needed");
    }
    if let Some(parents) = parents {
        row["required_by"] = json!(parents);
    }
    row
}

fn synthetic(rows: impl IntoIterator<Item = Value>) -> Answer<Vec<Installed>> {
    let rows: Vec<_> = rows.into_iter().collect();
    read_installed(&json!({"result": {"packages": rows}}))
}

fn transitions() -> Vec<Value> {
    serde_json::from_str(fixture!("catalog-installed-v1/approval-here.json")).unwrap()
}

fn open(
    subject: &PackageRef,
    inventory: &Inventory<'_>,
    saved: Option<Vec<PackageRef>>,
) -> (Opened, Asked) {
    let (dialog, asked) = Opened::open_approval(
        acts_on(subject),
        Noun::Persona,
        studio().clone(),
        Some("Studio".into()),
        inventory,
        saved,
        &Attempts::default(),
    )
    .unwrap();
    (dialog, asked.unwrap())
}

fn feed(
    dialog: &mut Opened,
    asked: &Asked,
    reply: Reply<Review>,
    inventory: &Inventory<'_>,
) -> usize {
    let mut keys = 0;
    dialog.prepared_approval(&here(), asked.ticket, reply, inventory, &mut || {
        keys += 1;
        format!("test-key-{keys}")
    });
    keys
}

fn now(inventory: Inventory<'_>) -> Now<'_> {
    Now {
        origin: Some(studio()),
        connection: Some(1),
        inventory,
    }
}

fn checked_local(
    subject: &PackageRef,
    now: &Now<'_>,
    limit: Option<Vec<PackageRef>>,
    case: &str,
    key: &str,
) -> Opened {
    let (mut dialog, asked) = Opened::open_approval(
        acts_on(subject),
        Noun::Persona,
        now.origin.unwrap().clone(),
        Some("Studio".into()),
        &now.inventory,
        limit,
        &Attempts::default(),
    )
    .unwrap();
    dialog.prepared_approval(
        &here(),
        asked.unwrap().ticket,
        review_reply(Op::CatalogReviewPrepare, result(REVIEW, case)),
        &now.inventory,
        &mut || key.into(),
    );
    assert!(
        dialog
            .view(&Attempts::default(), now)
            .confirm
            .unwrap()
            .enabled
    );
    dialog
}

fn checked_fleet() -> Opened {
    let (file, case) = ("cto-pair.json", "prepare-cto");
    let attempts = Attempts::default();
    let (mut dialog, asked) = Opened::open(opened(file, case), Noun::Persona, &attempts);
    dialog.prepared(
        &here(),
        asked.unwrap().ticket,
        review_reply(Op::CatalogReviewPrepare, result(file, case)),
        &attempts,
        &mut || "fleet".into(),
    );
    dialog
}

fn save(attempts: &mut Attempts, key: &str, file: &str, case: &str) {
    assert!(attempts.apply_answered(key, wire::apply_reply(result(file, case))));
    assert!(attempts.get(key).unwrap().is_saved());
}

#[test]
fn approve_here_excludes_fleet_writes_on_a_shared_non_root_name_in_both_orders() {
    let rows = synthetic([installed(FLOW, "flow", true, None)]);
    let empty = synthetic([]);
    let local_now = now(inventory(&rows));
    let fleet_now = now(inventory(&empty));
    for local_first in [false, true] {
        let mut attempts = Attempts::default();
        let mut local = checked_local(
            &v1(FLOW),
            &local_now,
            None,
            "prepare-dependency-only",
            "local",
        );
        let mut fleet = checked_fleet();
        let local_drawn = local.drawn(&attempts, &local_now);
        let fleet_drawn = fleet.drawn(&attempts, &fleet_now);
        assert!(fleet_drawn.tuple().is_some());
        let (first, first_drawn, first_now, second, second_drawn, second_now) = if local_first {
            (
                &mut local,
                &local_drawn,
                &local_now,
                &mut fleet,
                &fleet_drawn,
                &fleet_now,
            )
        } else {
            (
                &mut fleet,
                &fleet_drawn,
                &fleet_now,
                &mut local,
                &local_drawn,
                &local_now,
            )
        };
        first
            .dispatch(first_drawn, first_now, &mut attempts, |_| true)
            .unwrap();
        assert_eq!(
            second.dispatch(second_drawn, second_now, &mut attempts, |_| false),
            Err(Held::Pending),
            "local went first: {local_first}"
        );
        assert!(!second.view(&attempts, second_now).confirm.unwrap().enabled);
        assert!(
            second
                .poll(&attempts, second_now, &mut || panic!(
                    "overlap adopted the wrong attempt"
                ))
                .is_none()
        );
        assert!(second.attempt_key().is_none());

        let second_tuple = second_drawn.tuple().unwrap().clone();
        let candidate = Attempt::submitting(
            second_tuple,
            second.reviewed().unwrap(),
            Noun::Persona,
            second_now.origin.cloned(),
            None,
            None,
        );
        assert!(!attempts.bind(candidate));
    }
}

#[test]
fn approve_here_other_root_cannot_press_a_shared_mark_but_unrelated_skill_can() {
    let rows = synthetic([
        installed(PERSONA, "persona", false, None),
        installed(SECOND, "persona", false, None),
        installed(FLOW, "flow", true, Some(&[PERSONA, SECOND])),
        installed(SKILL, "skill", true, None),
    ]);
    let now = now(inventory(&rows));
    let mut attempts = Attempts::default();
    let mut first = checked_local(&v1(PERSONA), &now, None, ROOT_CASE, "first");
    let mut second = checked_local(
        &v1(SECOND),
        &now,
        None,
        "prepare-second-approved-root",
        "second",
    );
    let mut skill = checked_local(&v1(SKILL), &now, None, SKILL_CASE, "unrelated");
    let second_drawn = second.drawn(&attempts, &now);
    let sent = first
        .dispatch(&first.drawn(&attempts, &now), &now, &mut attempts, |_| true)
        .unwrap();
    assert_eq!(
        sent.request.params(),
        &json!({"request_key":"first", "review_id":"<review-1>", "review_digest":"<review-digest-1>"})
    );
    assert_eq!(attempts.get("first").unwrap().marked, [v1(FLOW)]);
    assert_eq!(
        second.dispatch(&second_drawn, &now, &mut attempts, |_| panic!(
            "shared mark reached gate"
        )),
        Err(Held::Pending)
    );
    assert_eq!(
        second
            .blocking_attempt(&attempts, &now)
            .unwrap()
            .tuple
            .request_key,
        "first"
    );
    skill
        .dispatch(&skill.drawn(&attempts, &now), &now, &mut attempts, |_| true)
        .unwrap();
    assert_eq!(
        attempts
            .unresolved_approvals()
            .map(|one| one.tuple.request_key.as_str())
            .collect::<Vec<_>>(),
        ["unrelated", "first"]
    );
}

#[test]
fn approve_here_reopen_uses_exact_operation_release_and_computer() {
    let rows = synthetic([installed(SKILL, "skill", true, None)]);
    let now = now(inventory(&rows));
    let mut attempts = Attempts::default();
    let mut dialog = checked_local(
        &v1(SKILL),
        &now,
        Some(vec![v1(SKILL)]),
        SKILL_CASE,
        "original",
    );
    let drawn = dialog.drawn(&attempts, &now);
    let tuple = drawn.tuple().unwrap();
    let fleet = Tuple {
        operation: Operation::Add,
        ..tuple.clone()
    };
    assert_ne!(tuple.operation(), fleet.operation());
    dialog
        .dispatch(&drawn, &now, &mut attempts, |_| true)
        .unwrap();
    assert!(attempts.apply_answered(
        "original",
        Reply::NoAnswer(CallError::OutcomeUnknown("lost".into()))
    ));
    assert!(
        attempts
            .unresolved(&ReviewKey::fleet(ROUTE, SKILL))
            .is_none()
    );
    let open_on = |subject: &PackageRef, origin| {
        Opened::open_approval(
            acts_on(subject),
            Noun::Skill,
            origin,
            Some("Studio".into()),
            &now.inventory,
            None,
            &attempts,
        )
    };
    let again = origin(2, Some("studio-id"));
    let (reopened, asked) = open_on(&v1(SKILL), again.clone()).unwrap();
    assert!(asked.is_none());
    assert_eq!(reopened.attempt_key(), Some("original"));
    assert!(
        reopened
            .review_key()
            .unwrap()
            .matches(&dialog.review_key().unwrap())
    );
    let (different, asked) =
        open_on(&v1(SKILL), origin(3, Some("same-name-different-id"))).unwrap();
    assert!(asked.is_some());
    assert!(
        !different
            .review_key()
            .unwrap()
            .matches(&dialog.review_key().unwrap())
    );
    assert!(open_on(&release(SKILL, "2.0.0"), again.clone()).is_none());
    let (unproven, asked) = open_on(&v1(SKILL), origin(4, None)).unwrap();
    assert!(asked.is_some());
    assert!(unproven.attempt_key().is_none());
    let resumed = Opened::resume_approval(&attempts, "original", 99).unwrap();
    assert!(
        resumed
            .check_status_on(&mut attempts, Some(&origin(4, None)))
            .is_none()
    );
    assert_eq!(
        resumed
            .check_status_on(&mut attempts, Some(&again))
            .unwrap()
            .key,
        "original"
    );

    for (other, allowed) in [
        (origin(2, Some("studio-id")), false),
        (origin(4, None), false),
        (origin(3, Some("same-name-different-id")), true),
    ] {
        let there = Now {
            origin: Some(&other),
            ..now
        };
        let mut next = checked_local(&v1(SKILL), &there, None, SKILL_CASE, "another-press");
        let drawn = next.drawn(&attempts, &there);
        assert_eq!(drawn.tuple().is_some(), allowed);
        if allowed {
            next.dispatch(&drawn, &there, &mut attempts, |_| true)
                .unwrap();
        }
    }
}

#[test]
fn approve_here_saved_fleet_offer_refuses_a_replacement_and_an_unsaved_direct_dependency() {
    let rows = synthetic([]);
    let now = now(inventory(&rows));
    let mut attempts = Attempts::default();
    let mut fleet = checked_fleet();
    fleet
        .dispatch(&fleet.drawn(&attempts, &now), &now, &mut attempts, |_| true)
        .unwrap();
    save(&mut attempts, "fleet", "cto-pair.json", "apply");
    let fleet = attempts
        .saved(&ReviewKey::fleet(ROUTE, PERSONA), Operation::Add)
        .unwrap();
    assert!(fleet.parts.contains(&v1(FLOW)));
    let root = installed(PERSONA, "persona", false, None);
    let linked = installed(FLOW, "flow", true, Some(&[PERSONA]));
    let direct = installed(FLOW, "flow", true, None);
    let linked_rows = synthetic([root.clone(), linked.clone()]);
    assert_eq!(
        fleet.approval_subject(&inventory(&linked_rows)),
        Some(v1(PERSONA))
    );
    let direct_rows = synthetic([root.clone(), direct.clone()]);
    assert_eq!(
        fleet.approval_subject(&inventory(&direct_rows)),
        Some(v1(FLOW))
    );

    let mut replacement = linked;
    replacement["version"] = json!("2.0.0");
    let replaced = synthetic([root.clone(), replacement]);
    assert_eq!(fleet.approval_subject(&inventory(&replaced)), None);
    assert!(
        inventory(&replaced)
            .affected_approval(&release(FLOW, "2.0.0"))
            .is_some()
    );

    let expanded = synthetic([root, direct, installed(SKILL, "skill", true, Some(&[FLOW]))]);
    assert_eq!(
        fleet.approval_subject(&inventory(&expanded)),
        None,
        "direct fallback would exceed the saved identities"
    );
}

#[test]
fn approve_here_recovery_and_review_again_never_widen_the_original_saved_limit() {
    let limit = vec![v1(PERSONA), v1(FLOW)];
    let rows = synthetic([
        installed(PERSONA, "persona", false, None),
        installed(FLOW, "flow", true, Some(&[PERSONA, SECOND])),
    ]);
    let first = now(inventory(&rows));
    let mut attempts = Attempts::default();
    let mut dialog = checked_local(
        &v1(PERSONA),
        &first,
        Some(limit.clone()),
        ROOT_CASE,
        "limited",
    );
    dialog
        .dispatch(
            &dialog.drawn(&attempts, &first),
            &first,
            &mut attempts,
            |_| true,
        )
        .unwrap();
    assert_eq!(attempts.get("limited").unwrap().saved_limit, Some(limit));
    assert!(attempts.apply_answered(
        "limited",
        Reply::NoAnswer(CallError::OutcomeUnknown("lost".into()))
    ));
    let (mut adopted, asked) = Opened::open_approval(
        acts_on(&v1(PERSONA)),
        Noun::Persona,
        studio().clone(),
        None,
        &first.inventory,
        None,
        &attempts,
    )
    .unwrap();
    assert!(asked.is_none());
    let mut resumed = Opened::resume_approval(&attempts, "limited", 99).unwrap();
    assert_eq!(
        resumed
            .check_status_on(&mut attempts, first.origin)
            .unwrap()
            .key,
        "limited"
    );
    assert!(attempts.status_answered(
        "limited",
        Reply::Read(wire::Status::Refused(Code::ReviewExpired))
    ));
    let extended = synthetic([
        installed(PERSONA, "persona", false, None),
        installed(FLOW, "flow", true, Some(&[PERSONA, SECOND])),
        installed(SKILL, "skill", true, Some(&[PERSONA])),
    ]);
    let next = now(inventory(&extended));
    for dialog in [&mut dialog, &mut adopted, &mut resumed] {
        dialog.poll(&attempts, &next, &mut || {
            panic!("a refusal is not a new authorization")
        });
        assert!(dialog.again_approval(&attempts, &next).is_none());
        let asked = dialog.again_approval(&attempts, &first).unwrap();
        assert_eq!(asked.request.op(), Op::CatalogReviewPrepare);
        assert_eq!(asked.request.params().get("replaces"), None);
    }
}

#[test]
fn approve_here_receipt_keeps_fleet_result_and_reads_all_reviewed_releases_on_its_origin() {
    let empty = synthetic([]);
    let fleet_now = now(inventory(&empty));
    let mut attempts = Attempts::default();
    let mut install = checked_fleet();
    install
        .dispatch(
            &install.drawn(&attempts, &fleet_now),
            &fleet_now,
            &mut attempts,
            |_| true,
        )
        .unwrap();
    save(&mut attempts, "fleet", "cto-pair.json", "apply");

    let root = installed(PERSONA, "persona", false, None);
    let flow = installed(FLOW, "flow", true, Some(&[PERSONA, SECOND]));
    let installed = synthetic([root.clone(), flow.clone()]);
    let now = now(inventory(&installed));
    let mut local = checked_local(&v1(PERSONA), &now, None, ROOT_CASE, "receipt");
    local
        .dispatch(&local.drawn(&attempts, &now), &now, &mut attempts, |_| true)
        .unwrap();
    save(&mut attempts, "receipt", REVIEW, "phone-apply");
    assert!(attempts.confirm_receipt("receipt", studio(), Some("Studio".into()), 3));
    let receipt = attempts
        .saved(&local.review_key().unwrap(), Operation::ApproveHere)
        .unwrap();
    assert_eq!(receipt.marked, [v1(FLOW)]);
    let fleet = attempts.saved_fleet(ROUTE, PERSONA).unwrap();
    assert_eq!(fleet.tuple.request_key, "fleet");
    assert_ne!(fleet.parts, receipt.parts);
    assert!(
        attempts
            .saved(&local.review_key().unwrap(), Operation::Add)
            .is_none()
    );
    assert_eq!(
        local.view(&attempts, &now).saved.as_deref(),
        Some("Approved @example/flow-board-tidy 1.0.0 for Studio.")
    );

    let mut waiting = flow.clone();
    waiting.as_object_mut().unwrap().remove("approval_here");
    waiting["here"] = json!("waiting");
    waiting["waiting_for"] = json!(["automations"]);
    let mut active = root.clone();
    active["here"] = json!("active");
    let assess = |root, flow, current, revision| {
        let rows = wire::readiness(
            &serde_json::to_vec(&json!({"result":{"packages":[root, flow]}})).unwrap(),
        )
        .unwrap();
        computers::receipt(receipt, current, revision, computers::Reading::Rows(&rows)).unwrap()
    };
    let fresh = assess(active.clone(), waiting.clone(), Some(studio()), 4);
    assert_eq!(fresh.status.words(), "Not ready yet");
    let before = assess(active.clone(), waiting.clone(), Some(studio()), 3);
    assert_eq!(before.status, Ready::Unknown);
    assert_eq!(
        assess(root.clone(), waiting.clone(), Some(studio()), 4).status,
        Ready::Unknown
    );
    assert_eq!(
        assess(root, flow, Some(studio()), 4).status,
        Ready::NeedsApproval
    );
    let other = origin(2, Some("another-studio"));
    waiting["here"] = json!("active");
    assert_eq!(
        assess(active.clone(), waiting.clone(), Some(studio()), 4).reasons,
        ["The persona and its automation are ready."]
    );
    let wrong = assess(active, waiting, Some(&other), 5);
    assert_eq!(
        (wrong.name, wrong.this_computer, wrong.status),
        ("Studio", false, Ready::Unknown)
    );
}

fn assert_no_apply(dialog: &mut Opened, inventory: Inventory<'_>) {
    let mut attempts = Attempts::default();
    let now = now(inventory);
    let drawn = dialog.drawn(&attempts, &now);
    let result = dialog.dispatch(&drawn, &now, &mut attempts, |_| {
        panic!("must not reach the input gate")
    });
    assert!(matches!(result, Err(Held::NotShown)));
}

fn assert_unable(dialog: &mut Opened, inventory: Inventory<'_>) {
    let attempts = Attempts::default();
    let view = dialog.view(&attempts, &now(inventory));
    let point = view.point.unwrap();
    assert_eq!(
        (point.label.as_str(), point.act),
        ("Some packages couldn’t be checked.", None)
    );
    assert_eq!(view.close, "Close");
    assert_eq!(dialog.escape(), Leave::Dismiss);
    assert!(!view.review && view.confirm.is_none());
    assert!(dialog.again(&attempts).is_none());
    assert_no_apply(dialog, inventory);
}

#[test]
fn approve_here_inventory_transitions_offer_only_exact_marked_pins() {
    let replies = transitions();
    assert_eq!(replies.len(), 4);
    for (record, expected) in replies.iter().zip([
        vec![v1(FLOW), v1(PERSONA)],
        vec![v1(FLOW)],
        vec![],
        vec![release(PERSONA, "2.0.0")],
    ]) {
        let installed = read_installed(&record["reply"]);
        let inventory = inventory(&installed);
        let releases = [v1(FLOW), v1(PERSONA), release(PERSONA, "2.0.0")];
        let mut marked = Vec::new();
        for subject in releases {
            if let Some(affected) = inventory.affected_approval(&subject) {
                assert_eq!(
                    affected.marked(),
                    std::slice::from_ref(&subject),
                    "{}",
                    record["case"]
                );
                marked.push(subject);
            }
        }
        assert_eq!(marked, expected, "{}", record["case"]);
    }
}

#[test]
fn approve_here_offer_is_local_and_walks_only_current_required_by_links() {
    let mut old = installed(FLOW, "flow", true, Some(&[PERSONA]));
    old["pinned"] = json!(false);
    old["here"] = json!("active");
    old["version"] = json!("0.9.0");
    let mut flow = installed(FLOW, "flow", true, Some(&[X, Y]));
    flow["title"] = json!(PERSONA);
    let root = installed(PERSONA, "persona", false, None);
    let bridge = installed(X, "persona", false, Some(&[PERSONA]));
    let second = installed(Y, "persona", false, Some(&[X, PERSONA]));
    let linked = synthetic([root.clone(), bridge, second, flow.clone(), old.clone()]);
    let subject = v1(PERSONA);
    assert_eq!(
        inventory(&linked)
            .affected_approval(&subject)
            .unwrap()
            .marked(),
        [v1(FLOW)]
    );
    let stale = Inventory {
        current: false,
        ..inventory(&linked)
    };
    assert!(stale.affected_approval(&subject).is_none());
    assert!(stale.affected_approval(&v1(FLOW)).is_none());

    // Missing X and Y, an old version's link, and a usage report cannot
    // provide any current path from the subject.
    flow["used_by"]["agents"] = json!([PERSONA]);
    let broken = synthetic([root, flow, old]);
    assert!(inventory(&broken).affected_approval(&subject).is_none());
    assert!(
        inventory(&broken)
            .affected_approval(&release(FLOW, "0.9.0"))
            .is_none()
    );
    assert_eq!(
        inventory(&broken)
            .affected_approval(&v1(FLOW))
            .unwrap()
            .marked(),
        [v1(FLOW)]
    );
}

#[test]
fn approve_here_recorded_one_mark_cannot_authorize_the_two_mark_inventory() {
    let installed = read_installed(&transitions()[0]["reply"]);
    let inventory = inventory(&installed);
    let (mut dialog, asked) = open(&v1(PERSONA), &inventory, None);
    assert_eq!(body(&asked.request), request(REVIEW, ROOT_CASE));
    let checking = dialog.view(&Attempts::default(), &now(inventory));
    assert_eq!(
        (
            checking.heading.as_str(),
            checking.point.unwrap().label.as_str(),
            checking.close
        ),
        ("Review for Studio", "Checking this version…", "Cancel")
    );
    let reply = review_reply(Op::CatalogReviewPrepare, result(REVIEW, ROOT_CASE));
    assert_eq!(feed(&mut dialog, &asked, reply, &inventory), 0);
    assert_unable(&mut dialog, inventory);
}

#[test]
fn approve_here_two_marks_are_admissible_in_review_order() {
    let installed = read_installed(&transitions()[0]["reply"]);
    let inventory = inventory(&installed);
    let (mut dialog, asked) = open(&v1(PERSONA), &inventory, None);
    let mut reply = answer(REVIEW, ROOT_CASE);
    let packages = reply["result"]["packages"].as_array_mut().unwrap();
    let root = packages
        .iter_mut()
        .find(|row| row["name"] == PERSONA)
        .unwrap();
    root["approval_here"] = json!("needed");
    assert_eq!(
        feed(
            &mut dialog,
            &asked,
            Reply::Read(decoded(&reply)),
            &inventory
        ),
        1
    );
    let reviewed = dialog.reviewed().unwrap();
    assert!(reviewed.assessment().approvable());
    assert_eq!(reviewed.marked(), [v1(FLOW), v1(PERSONA)]);
    let now = now(inventory);
    let mut attempts = Attempts::default();
    let drawn = dialog.drawn(&attempts, &now);
    let sent = dialog
        .dispatch(&drawn, &now, &mut attempts, |_| true)
        .unwrap();
    assert_eq!(sent.request.op(), Op::CatalogReviewApply);
    assert_eq!(
        attempts.get(&sent.key).unwrap().marked,
        [v1(FLOW), v1(PERSONA)]
    );
    assert_eq!(
        dialog.dispatch(&drawn, &now, &mut attempts, |_| false),
        Err(Held::Stale)
    );
}

fn linked_reply() -> Value {
    let mut reply = answer(REVIEW, ROOT_CASE);
    reply_row(&mut reply, PERSONA)["approval_here"] = json!("needed");
    reply
}

fn reply_row<'a>(reply: &'a mut Value, package: &str) -> &'a mut Value {
    reply["result"]["packages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["name"] == package)
        .unwrap()
}

#[test]
fn approve_here_conflicting_pins_and_cycles_cannot_broaden_self_approval() {
    for cycle in [false, true] {
        let rows = |marked| {
            let root_parents: Option<&[&str]> = cycle.then_some(&[FLOW]);
            let mut rows = vec![
                installed(PERSONA, "persona", marked, root_parents),
                installed(FLOW, "flow", true, Some(&[PERSONA])),
            ];
            if !cycle {
                let mut conflict = rows[1].clone();
                conflict["version"] = json!("2.0.0");
                rows.push(conflict);
            }
            synthetic(rows)
        };
        assert!(
            inventory(&rows(false))
                .affected_approval(&v1(PERSONA))
                .is_none()
        );
        let rows = rows(true);
        let inventory = inventory(&rows);
        assert_eq!(
            inventory.affected_approval(&v1(PERSONA)).unwrap().marked(),
            [v1(PERSONA)]
        );
        if cycle {
            assert_eq!(
                inventory.affected_approval(&v1(FLOW)).unwrap().marked(),
                [v1(FLOW)]
            );
        }
        let (mut dialog, asked) = open(&v1(PERSONA), &inventory, None);
        let mut reply = linked_reply();
        assert_eq!(
            feed(
                &mut dialog,
                &asked,
                Reply::Read(decoded(&reply)),
                &inventory
            ),
            0
        );
        assert_unable(&mut dialog, inventory);

        // The marked subject alone still admits a review.
        reply["result"]["packages"]
            .as_array_mut()
            .unwrap()
            .retain(|row| row["name"] == PERSONA);
        reply["result"]["sections"] = json!([]);
        reply["result"]["sources"] = json!([]);
        let (mut dialog, asked) = open(&v1(PERSONA), &inventory, None);
        assert_eq!(
            feed(
                &mut dialog,
                &asked,
                Reply::Read(decoded(&reply)),
                &inventory
            ),
            1
        );
        assert_eq!(dialog.reviewed().unwrap().marked(), [v1(PERSONA)]);
    }
}

#[test]
fn approve_here_union_cycle_can_run_through_an_unreviewed_pin() {
    // P names X, X names F, and F's inventory has no parent information.
    // The review's P -> F edge closes F -> X -> P.
    let p = installed(PERSONA, "persona", true, Some(&[X]));
    let f = installed(FLOW, "flow", true, None);
    let reply = decoded(&linked_reply());
    let cycle = synthetic([
        p.clone(),
        f.clone(),
        installed(X, "persona", false, Some(&[FLOW])),
    ]);
    let open_graph = synthetic([p, f, installed(X, "persona", false, None)]);
    for (rows, expected) in [(cycle, 0), (open_graph, 1)] {
        let inventory = inventory(&rows);
        assert_eq!(
            inventory.affected_approval(&v1(PERSONA)).unwrap().marked(),
            [v1(PERSONA)]
        );
        let (mut dialog, asked) = open(&v1(PERSONA), &inventory, None);
        assert_eq!(
            feed(&mut dialog, &asked, Reply::Read(reply.clone()), &inventory),
            expected
        );
        if expected == 0 {
            assert_unable(&mut dialog, inventory);
        } else {
            assert_eq!(dialog.reviewed().unwrap().marked(), [v1(FLOW), v1(PERSONA)]);
        }
    }
}

#[test]
fn approve_here_refuses_a_pin_conflict_reachable_only_through_a_review_edge() {
    let rows = inventory_with_pin_conflict(FLOW);
    let inventory = inventory(&rows);
    let subject = v1(PERSONA);
    assert_eq!(
        inventory.affected_approval(&subject).unwrap().marked(),
        std::slice::from_ref(&subject)
    );
    let (mut dialog, asked) = open(&subject, &inventory, None);
    assert_eq!(
        feed(
            &mut dialog,
            &asked,
            Reply::Read(decoded(&linked_reply())),
            &inventory
        ),
        0,
        "the review-only link reached a package with conflicting pins"
    );
    assert_unable(&mut dialog, inventory);

    // The conflict still allows a review of the marked flow alone.
    let (mut direct, asked) = open(&v1(FLOW), &inventory, None);
    assert_eq!(
        feed(
            &mut direct,
            &asked,
            review_reply(
                Op::CatalogReviewPrepare,
                result(REVIEW, "prepare-dependency-only")
            ),
            &inventory
        ),
        1
    );
    assert_eq!(direct.reviewed().unwrap().marked(), [v1(FLOW)]);
}

#[test]
fn approve_here_admits_the_review_when_the_pin_conflict_is_unrelated() {
    let rows = inventory_with_pin_conflict(Y);
    let inventory = inventory(&rows);
    let (mut dialog, asked) = open(&v1(PERSONA), &inventory, None);
    assert_eq!(
        feed(
            &mut dialog,
            &asked,
            Reply::Read(decoded(&linked_reply())),
            &inventory
        ),
        1
    );
    assert_eq!(dialog.reviewed().unwrap().marked(), [v1(FLOW), v1(PERSONA)]);
}

fn inventory_with_pin_conflict(parent: &str) -> Answer<Vec<Installed>> {
    // The flow has no recorded parent. The review links it to the
    // persona, so X's two pins matter only if X is required by the flow.
    let x1 = installed(X, "persona", false, Some(&[parent]));
    let mut x2 = x1.clone();
    x2["version"] = json!("2.0.0");
    synthetic([
        installed(PERSONA, "persona", true, None),
        installed(FLOW, "flow", true, None),
        installed(Y, "persona", false, None),
        x1,
        x2,
    ])
}

#[test]
fn approve_here_reachable_three_edge_path_and_exact_saved_limit() {
    let mut reply = answer(REVIEW, ROOT_CASE);
    let persona = reply_row(&mut reply, PERSONA).clone();
    let mut x = persona.clone();
    x["name"] = json!(X);
    x["parents"] = json!([PERSONA]);
    let mut y = persona;
    y["name"] = json!(Y);
    y["parents"] = json!([X]);
    reply_row(&mut reply, FLOW)["parents"] = json!([Y]);
    reply["result"]["packages"]
        .as_array_mut()
        .unwrap()
        .extend([x, y]);
    let rows = synthetic([
        installed(PERSONA, "persona", false, None),
        installed(FLOW, "flow", true, Some(&[Y])),
        installed(X, "persona", false, Some(&[PERSONA])),
        installed(Y, "persona", false, Some(&[X])),
    ]);
    let inventory = inventory(&rows);
    let (mut dialog, asked) = open(&v1(PERSONA), &inventory, Some(vec![v1(PERSONA), v1(FLOW)]));
    assert_eq!(
        feed(
            &mut dialog,
            &asked,
            Reply::Read(decoded(&reply)),
            &inventory
        ),
        0
    );
    assert_unable(&mut dialog, inventory);
    let all = Some(vec![v1(PERSONA), v1(FLOW), v1(X), v1(Y)]);
    let (mut dialog, asked) = open(&v1(PERSONA), &inventory, all.clone());
    assert_eq!(
        feed(
            &mut dialog,
            &asked,
            Reply::Read(decoded(&reply)),
            &inventory
        ),
        1
    );
    assert_eq!(dialog.reviewed().unwrap().marked(), [v1(FLOW)]);

    // Inventory links can't replace a required link missing from the review.
    reply_row(&mut reply, Y)["parents"] = json!([]);
    let (mut dialog, asked) = open(&v1(PERSONA), &inventory, all);
    assert_eq!(
        feed(
            &mut dialog,
            &asked,
            Reply::Read(decoded(&reply)),
            &inventory
        ),
        0
    );
    assert_unable(&mut dialog, inventory);
}

#[test]
fn approve_here_refuses_known_empty_external_only_and_unhelpful_branches() {
    let mut reply = linked_reply();
    for parent_list in [Some([].as_slice()), None] {
        let rows = synthetic([
            installed(PERSONA, "persona", true, None),
            installed(FLOW, "flow", true, parent_list),
        ]);
        let inventory = inventory(&rows);
        let (mut dialog, asked) = open(&v1(PERSONA), &inventory, None);
        if parent_list.is_none() {
            reply_row(&mut reply, FLOW)["parents"] = json!([X]);
        }
        assert_eq!(
            feed(
                &mut dialog,
                &asked,
                Reply::Read(decoded(&reply)),
                &inventory
            ),
            0
        );
        assert_unable(&mut dialog, inventory);
    }
    let mut direct = answer(REVIEW, "prepare-dependency-only");
    reply_row(&mut direct, FLOW)["parents"] = json!([PERSONA, X]);
    let rows = synthetic([installed(FLOW, "flow", true, None)]);
    let inventory = inventory(&rows);
    let (mut dialog, asked) = open(&v1(FLOW), &inventory, None);
    assert_eq!(
        feed(
            &mut dialog,
            &asked,
            Reply::Read(decoded(&direct)),
            &inventory
        ),
        1
    );
    assert_eq!(dialog.reviewed().unwrap().marked(), [v1(FLOW)]);

    let mut sibling = linked_reply();
    let mut unmarked = reply_row(&mut sibling, PERSONA).clone();
    unmarked["name"] = json!(X);
    unmarked["parents"] = json!([PERSONA]);
    unmarked.as_object_mut().unwrap().remove("approval_here");
    sibling["result"]["packages"]
        .as_array_mut()
        .unwrap()
        .push(unmarked);
    let rows = synthetic([
        installed(FLOW, "flow", true, None),
        installed(PERSONA, "persona", true, None),
        installed(X, "persona", false, Some(&[PERSONA])),
    ]);
    let inventory = self::inventory(&rows);
    let (mut dialog, asked) = open(&v1(PERSONA), &inventory, None);
    assert_eq!(
        feed(
            &mut dialog,
            &asked,
            Reply::Read(decoded(&sibling)),
            &inventory
        ),
        0
    );
    assert_unable(&mut dialog, inventory);
}

#[test]
fn approve_here_refuses_contradictory_rows_and_fleet_changes() {
    let rows = synthetic([
        installed(FLOW, "flow", true, None),
        installed(PERSONA, "persona", true, None),
    ]);
    let inventory = inventory(&rows);
    let mut replies = Vec::new();
    for (field, bad) in [
        ("kind", json!("skill")),
        ("version", json!("2.0.0")),
        ("status", json!("pending")),
        ("status", json!("added")),
        ("from_version", json!("0.9.0")),
    ] {
        let mut reply = linked_reply();
        reply_row(&mut reply, FLOW)[field] = bad;
        replies.push(reply);
    }
    let mut duplicate = linked_reply();
    let row = reply_row(&mut duplicate, PERSONA).clone();
    duplicate["result"]["packages"]
        .as_array_mut()
        .unwrap()
        .push(row);
    replies.push(duplicate);
    for operation in ["add", "update"] {
        let mut reply = linked_reply();
        reply["result"]["change"] = json!({(operation): {"name": PERSONA, "version": "1.0.0"}});
        for row in reply["result"]["packages"].as_array_mut().unwrap() {
            row.as_object_mut().unwrap().remove("approval_here");
        }
        let reviewed = decoded(&reply);
        assert!(
            assess(&acts_on(&v1(PERSONA)), &here(), &reviewed)
                .blockers
                .contains(&Blocker::NotThisOpening(Binding::Operation))
        );
        replies.push(reply);
    }
    for reply in replies {
        let (mut dialog, asked) = open(&v1(PERSONA), &inventory, None);
        // The wire reader can reject some contradictions before they get
        // to the dialog. Either way, the only action offered is Close.
        let reply = review_reply(
            Op::CatalogReviewPrepare,
            Ok(serde_json::to_vec(&reply).unwrap()),
        );
        assert_eq!(feed(&mut dialog, &asked, reply, &inventory), 0);
        assert_unable(&mut dialog, inventory);
    }

    for operation in [Operation::Add, Operation::Update] {
        let opening = Opening {
            operation,
            ..acts_on(&v1(PERSONA))
        };
        let reviewed = Reviewed::new(opening, &here(), decoded(&linked_reply()));
        assert!(
            reviewed
                .assessment()
                .blockers
                .contains(&Blocker::NotThisOpening(Binding::Operation))
        );
        assert!(reviewed.approval().is_none());
    }

    let rows = synthetic([
        installed(FLOW, "flow", false, None),
        installed(PERSONA, "persona", true, None),
    ]);
    let inventory = self::inventory(&rows);
    let (mut dialog, asked) = open(&v1(PERSONA), &inventory, None);
    assert_eq!(
        feed(
            &mut dialog,
            &asked,
            Reply::Read(decoded(&linked_reply())),
            &inventory
        ),
        0
    );
    assert_unable(&mut dialog, inventory);
}

#[test]
fn approve_here_requires_typed_flow_coverage_and_matching_source() {
    let rows = synthetic([
        installed(PERSONA, "persona", true, None),
        installed(FLOW, "flow", true, None),
    ]);
    let inventory = inventory(&rows);
    let mut report = linked_reply();
    report["result"]["sections"] = json!([{"module_id": "automations", "label": "Automations",
        "text": "The flow is checked.", "packages": [{"package": FLOW, "version": "1.0.0"}]}]);
    report["result"]["sources"] = json!([]);
    let mut missing = linked_reply();
    missing["result"]["sources"] = json!([]);
    let mut wrong = linked_reply();
    wrong["result"]["sources"][0]["version"] = json!("0.9.0");
    let mut duplicate = linked_reply();
    let facts = duplicate["result"]["sections"][0]["facts"]
        .as_array_mut()
        .unwrap();
    facts.push(facts[0].clone());
    for reply in [report, missing, wrong, duplicate] {
        let (mut dialog, asked) = open(&v1(PERSONA), &inventory, None);
        assert_eq!(
            feed(
                &mut dialog,
                &asked,
                Reply::Read(decoded(&reply)),
                &inventory
            ),
            0
        );
        assert_unable(&mut dialog, inventory);
    }
}

#[test]
fn approve_here_standalone_skill_allows_empty_but_not_omitted_arrays() {
    let rows = synthetic([installed(SKILL, "skill", true, None)]);
    let inventory = inventory(&rows);
    let (mut dialog, asked) = open(&v1(SKILL), &inventory, None);
    let reply = review_reply(Op::CatalogReviewPrepare, result(REVIEW, SKILL_CASE));
    assert_eq!(feed(&mut dialog, &asked, reply, &inventory), 1);
    assert_eq!(dialog.reviewed().unwrap().marked(), [v1(SKILL)]);
    assert_eq!(
        dialog
            .view(&Attempts::default(), &now(inventory))
            .confirm
            .unwrap()
            .words,
        "Approve for Studio"
    );
    for member in ["sections", "sources"] {
        let mut reply = answer(REVIEW, SKILL_CASE);
        reply["result"].as_object_mut().unwrap().remove(member);
        let reply = review_reply(
            Op::CatalogReviewPrepare,
            Ok(serde_json::to_vec(&reply).unwrap()),
        );
        assert!(matches!(reply, Reply::Unreadable(Failure::Malformed(_))));
        let (mut dialog, asked) = open(&v1(SKILL), &inventory, None);
        assert_eq!(feed(&mut dialog, &asked, reply, &inventory), 0);
        assert_unable(&mut dialog, inventory);
    }
}

#[test]
fn approve_here_marked_plugin_needs_a_connector_fact() {
    let rows = synthetic([installed(SKILL, "plugin", true, None)]);
    let inventory = inventory(&rows);
    let mut reply = answer(REVIEW, SKILL_CASE);
    reply["result"]["subject"]["kind"] = json!("plugin");
    reply_row(&mut reply, SKILL)["kind"] = json!("plugin");
    let (mut dialog, asked) = open(&v1(SKILL), &inventory, None);
    assert_eq!(
        feed(
            &mut dialog,
            &asked,
            Reply::Read(decoded(&reply)),
            &inventory
        ),
        0
    );
    assert_unable(&mut dialog, inventory);
    reply["result"]["sections"] = json!([{"module_id": "connectors", "label": "Connectors", "facts": [{
        "package": SKILL, "version": "1.0.0", "connector": {
            "name": "Board", "url": "https://example.test/board", "tools": "from_server"
        }, "choices": [], "needs": [], "update": null, "warnings": []
    }]}]);
    let (mut dialog, asked) = open(&v1(SKILL), &inventory, None);
    assert_eq!(
        feed(
            &mut dialog,
            &asked,
            Reply::Read(decoded(&reply)),
            &inventory
        ),
        1
    );
    assert_eq!(dialog.reviewed().unwrap().marked(), [v1(SKILL)]);
}

#[test]
fn clearing_a_mark_while_preparing_retires_the_opening_even_if_the_mark_returns() {
    let active = synthetic([installed(SKILL, "skill", true, None)]);
    let cleared = synthetic([installed(SKILL, "skill", false, None)]);
    let attempts = Attempts::default();
    for (middle, should_end) in [(&active, false), (&cleared, true)] {
        let (mut dialog, asked) = open(&v1(SKILL), &inventory(&active), None);
        let interim = Inventory {
            revision: 2,
            ..inventory(middle)
        };
        assert!(
            dialog
                .poll(&attempts, &now(interim), &mut || panic!("unexpected key"))
                .is_none()
        );
        let current = Inventory {
            revision: 3,
            ..inventory(&active)
        };
        let keys = feed(
            &mut dialog,
            &asked,
            review_reply(Op::CatalogReviewPrepare, result(REVIEW, SKILL_CASE)),
            &current,
        );
        if should_end {
            assert_eq!(keys, 0, "a late reply revived a retired opening");
            assert!(dialog.reviewed().is_none());
            assert_eq!(
                dialog.ending(),
                Some(&Ending::LocalApproval(
                    ApprovalStage::BeforePress,
                    ApprovalEnding::Changed
                ))
            );
            assert_no_apply(&mut dialog, current);
        } else {
            assert_eq!(keys, 1);
            assert_eq!(dialog.reviewed().unwrap().marked(), [v1(SKILL)]);
        }
    }
}

#[test]
fn a_pending_prepare_is_reissued_once_under_the_current_inventory_ticket() {
    let active = synthetic([installed(SKILL, "skill", true, None)]);
    let unrelated = synthetic([
        installed(SKILL, "skill", true, None),
        installed(X, "persona", true, None),
    ]);
    let cleared = synthetic([installed(SKILL, "skill", false, None)]);
    let attempts = Attempts::default();
    for interim in [
        Inventory {
            current: false,
            revision: 2,
            ..inventory(&cleared)
        },
        Inventory {
            revision: 2,
            ..inventory(&unrelated)
        },
    ] {
        let (mut dialog, asked) = open(&v1(SKILL), &inventory(&active), None);
        let current = Inventory {
            revision: if interim.current { 2 } else { 3 },
            ..inventory(&unrelated)
        };
        if !interim.current {
            assert!(
                dialog
                    .poll_approval_reads(&now(interim), false, None, true)
                    .is_empty()
            );
            assert!(dialog.ending().is_none());
            assert!(
                !dialog
                    .view(&attempts, &now(interim))
                    .confirm
                    .unwrap()
                    .enabled
            );
        }
        let fresh = dialog.poll_approval_reads(&now(current), false, None, true);
        let [fresh] = fresh.as_slice() else {
            panic!("expected one new prepare")
        };
        assert_eq!(fresh.request, asked.request);
        assert_ne!(fresh.ticket, asked.ticket);
        assert!(
            dialog
                .poll_approval_reads(&now(current), false, None, true)
                .is_empty()
        );
        assert_eq!(
            feed(
                &mut dialog,
                &asked,
                review_reply(Op::CatalogReviewPrepare, result(REVIEW, SKILL_CASE)),
                &current
            ),
            0,
            "the pre-refresh ticket is retired"
        );
        assert_eq!(
            feed(
                &mut dialog,
                fresh,
                review_reply(Op::CatalogReviewPrepare, result(REVIEW, SKILL_CASE)),
                &current,
            ),
            1
        );
        assert_eq!(dialog.reviewed().unwrap().marked(), [v1(SKILL)]);
    }
}

#[test]
fn approve_here_resumes_the_pending_source_range_with_a_new_ticket() {
    let rows = synthetic([installed(FLOW, "flow", true, None)]);
    let now = now(inventory(&rows));
    let attempts = Attempts::default();
    let mut dialog = checked_local(&v1(FLOW), &now, None, "prepare-dependency-only", "flow");
    let source = dialog
        .reviewed()
        .unwrap()
        .assessment()
        .cards()
        .next()
        .unwrap()
        .script
        .as_ref()
        .unwrap()
        .source_ref
        .clone();
    let first = dialog.open_script(&source).unwrap();
    let second = dialog
        .script_answered(
            &here(),
            first.ticket,
            recorded_range("cto-pair.json", "source-first-chunk"),
            &mut || panic!("a source read cannot issue a write key"),
        )
        .unwrap();
    let gap = AttemptOrigin {
        service: None,
        ..studio().clone()
    };
    let interrupted = Now {
        origin: Some(&gap),
        inventory: Inventory {
            current: false,
            revision: 2,
            ..now.inventory
        },
        ..now
    };
    assert!(
        dialog
            .poll_approval_reads(&interrupted, false, None, false)
            .is_empty()
    );
    let view = dialog.view(&attempts, &interrupted);
    assert!(view.review);
    assert_eq!(view.point.unwrap().label, "Checking this version…");
    assert_eq!(view.close, words::CANCEL);
    assert!(!view.confirm.unwrap().enabled);
    assert!(
        dialog
            .script_answered(
                &here(),
                second.ticket,
                recorded_range("cto-pair.json", "source-last-chunk"),
                &mut || panic!("a retired read cannot issue a write key"),
            )
            .is_none()
    );

    let mut same_incarnation = studio().clone();
    same_incarnation.service.as_mut().unwrap().watch += 1;
    let refreshed = Now {
        origin: Some(&same_incarnation),
        inventory: Inventory {
            revision: 3,
            ..now.inventory
        },
        ..now
    };
    let resumed = dialog.poll_approval_reads(&refreshed, false, None, true);
    let [resumed] = resumed.as_slice() else {
        panic!("expected one resumed range")
    };
    assert_eq!(
        [&first, &second, resumed].map(|asked| asked.request.params()["offset"].as_u64().unwrap()),
        [0, 16_384, 16_384],
    );
    assert_ne!(first.ticket, second.ticket);
    assert_ne!(
        second.ticket, resumed.ticket,
        "retired range ticket was reused"
    );
    assert_eq!(second.request, resumed.request);
    assert!(
        dialog
            .poll_approval_reads(&refreshed, false, None, true)
            .is_empty()
    );
    let mut accept = |ticket| {
        dialog.script_answered(
            &here(),
            ticket,
            recorded_range("cto-pair.json", "source-last-chunk"),
            &mut || panic!("a source read cannot issue a write key"),
        )
    };
    assert!(accept(second.ticket).is_none());
    assert!(!dialog.view(&attempts, &refreshed).confirm.unwrap().enabled);
    assert_eq!(
        dialog.reviewed().unwrap().script(&source),
        Disclosure::Loading
    );
    assert!(
        dialog
            .script_answered(
                &here(),
                resumed.ticket,
                recorded_range("cto-pair.json", "source-last-chunk"),
                &mut || panic!("a source read cannot issue a write key"),
            )
            .is_none()
    );
    let Disclosure::Shown(text) = dialog.reviewed().unwrap().script(&source) else {
        panic!("the recorded last range should verify the whole source");
    };
    assert_eq!(text.len(), 20_033);
    assert_eq!(
        digest(text.as_bytes()),
        "24c0034600c59abbf747a307e16e975f19fc93f02a0b0e0753d482361864f23c"
    );
    assert!(dialog.view(&attempts, &refreshed).confirm.unwrap().enabled);
}

#[test]
fn approve_here_terminal_watch_refusal_ends_before_press_without_retry() {
    use crate::wire::projects::installed_watch::Refusal as WatchRefusal;

    let rows = synthetic([installed(SKILL, "skill", true, None)]);
    let inventory = inventory(&rows);
    let origin = AttemptOrigin {
        service: None,
        ..studio().clone()
    };
    let now = Now {
        origin: Some(&origin),
        ..now(inventory)
    };
    let attempts = Attempts::default();
    for (refusal, ending, words) in [
        (
            WatchRefusal::NotOffered,
            ApprovalEnding::OlderService,
            words::APPROVAL_UNSUPPORTED,
        ),
        (
            WatchRefusal::Denied,
            ApprovalEnding::Refused(Code::CallerForbidden { local_only: false }),
            "You can’t approve this version here.",
        ),
    ] {
        let (mut dialog, pending) = open(&v1(SKILL), &inventory, None);
        assert!(
            dialog
                .poll_approval_reads(&now, false, Some(refusal), false)
                .is_empty()
        );
        assert_eq!(
            feed(
                &mut dialog,
                &pending,
                review_reply(Op::CatalogReviewPrepare, result(REVIEW, SKILL_CASE)),
                &inventory,
            ),
            0
        );
        assert_eq!(
            dialog.ending(),
            Some(&Ending::LocalApproval(ApprovalStage::BeforePress, ending))
        );
        let view = dialog.view(&attempts, &now);
        assert_eq!(view.heading, "Review for Studio");
        assert_eq!(view.close, "Close");
        assert!(view.confirm.is_none());
        let point = view.point.unwrap();
        assert_eq!(point.label, words);
        assert!(point.act.is_none());
    }
}

#[test]
fn approve_here_failed_reread_and_replaced_incarnation_never_reissue_prepare() {
    let rows = synthetic([installed(SKILL, "skill", true, None)]);
    let installed = inventory(&rows);
    let mut origin = studio().clone();
    origin.service.as_mut().unwrap().incarnation = "replacement".into();
    let replaced = Now {
        origin: Some(&origin),
        ..now(installed)
    };
    let failed = now(Inventory {
        current: false,
        revision: 2,
        ..installed
    });
    for (now, read_failed, ending) in [
        (failed, true, Ending::Unverified),
        (
            replaced,
            false,
            // A replaced service is a changed connection, not a new version.
            Ending::LocalApproval(ApprovalStage::BeforePress, ApprovalEnding::TargetChanged),
        ),
    ] {
        let (mut dialog, pending) = open(&v1(SKILL), &installed, None);
        assert!(
            dialog
                .poll_approval_reads(&now, read_failed, None, true)
                .is_empty()
        );
        assert_eq!(dialog.ending(), Some(&ending));
        assert!(
            dialog
                .view(&Attempts::default(), &now)
                .point
                .unwrap()
                .act
                .is_none()
        );
        assert_eq!(
            feed(
                &mut dialog,
                &pending,
                review_reply(Op::CatalogReviewPrepare, result(REVIEW, SKILL_CASE)),
                &installed,
            ),
            0
        );
    }
}

#[test]
fn update_first_blocks_non_root_approval_unless_computers_are_proven_different() {
    let mut update = answer("states.json", "prepare-update");
    with_flow_comparison(&mut update["result"]);
    let mut child = answer(REVIEW, SKILL_CASE)["result"]["packages"][0].clone();
    child.as_object_mut().unwrap().remove("approval_here");
    child["parents"] = json!([FLOW]);
    update["result"]["packages"]
        .as_array_mut()
        .unwrap()
        .push(child);
    let original = synthetic([installed(FLOW, "flow", false, None)]);
    let target = synthetic([installed(SKILL, "skill", true, None)]);
    let a = origin(1, Some("a"));
    let same_a = origin(2, Some("a"));
    let b = origin(2, Some("b"));
    let original_unknown = origin(1, None);
    let target_unknown = origin(2, None);
    for (from, to, allowed) in [
        (&a, &same_a, false),
        (&a, &b, true),
        (&original_unknown, &b, false),
        (&a, &target_unknown, false),
    ] {
        let mut attempts = Attempts::default();
        let (mut fleet, prepare) = Opened::open(
            opened("states.json", "prepare-update"),
            Noun::Flow,
            &attempts,
        );
        fleet.prepared(
            &here(),
            prepare.unwrap().ticket,
            Reply::Read(decoded(&update)),
            &attempts,
            &mut || "update".into(),
        );
        let update_now = Now {
            origin: Some(from),
            ..now(inventory(&original))
        };
        let update_drawn = fleet.drawn(&attempts, &update_now);
        let approve_now = Now {
            origin: Some(to),
            ..now(inventory(&target))
        };
        let mut approval = checked_local(&v1(SKILL), &approve_now, None, SKILL_CASE, "approval");
        let approval_drawn = approval.drawn(&attempts, &approve_now);
        let first = fleet
            .dispatch(&update_drawn, &update_now, &mut attempts, |_| true)
            .unwrap();
        let pending = attempts.get(&first.key).unwrap();
        assert_eq!(pending.tuple.operation, Operation::Update);
        assert_ne!(pending.tuple.package, SKILL);
        assert!(pending.parts.contains(&v1(SKILL)));
        let mut reached_gate = 0;
        let result = approval.dispatch(&approval_drawn, &approve_now, &mut attempts, |_| {
            reached_gate += 1;
            true
        });
        assert_eq!(reached_gate, usize::from(allowed), "{from:?} -> {to:?}");
        if allowed {
            assert_ne!(result.unwrap().key, first.key);
        } else {
            assert_eq!(result, Err(Held::Pending));
            assert!(approval.attempt_key().is_none());
        }
    }
}

#[test]
fn approve_here_learns_a_missing_id_only_before_losing_dispatch_continuity() {
    let rows = synthetic([installed(SKILL, "skill", true, None)]);
    let before = origin(1, None);
    let after = origin(1, Some("a"));
    let reconnected = origin(2, Some("a"));
    let mut restarted = after.clone();
    restarted.service.as_mut().unwrap().watch += 1;
    let dispatch = Now {
        origin: Some(&before),
        ..now(inventory(&rows))
    };
    for (proof, learned) in [(&reconnected, false), (&restarted, false), (&after, true)] {
        let mut attempts = Attempts::default();
        let mut dialog = checked_local(&v1(SKILL), &dispatch, None, SKILL_CASE, "approval");
        let drawn = dialog.drawn(&attempts, &dispatch);
        dialog
            .dispatch(&drawn, &dispatch, &mut attempts, |_| true)
            .unwrap();
        assert!(attempts.apply_answered("approval", no_answer()));
        assert_eq!(attempts.observe_origin(proof), learned);
        let attempt = attempts.get("approval").unwrap();
        assert_eq!(
            attempt.origin.as_ref().unwrap().computer.as_deref(),
            learned.then_some("a")
        );
        let check = dialog.check_status_on(&mut attempts, Some(&reconnected));
        assert_eq!(
            check.as_ref().map(|sent| sent.key.as_str()),
            learned.then_some("approval")
        );
        if !learned {
            let view = dialog.view(
                &attempts,
                &Now {
                    origin: Some(&reconnected),
                    ..dispatch
                },
            );
            let point = view.point.unwrap();
            assert_eq!(
                (point.label.as_str(), point.aside.as_deref()),
                (
                    "Studio hasn\u{2019}t confirmed the result.",
                    Some("Reconnect to Studio to check the status.")
                )
            );
            assert!(point.act.is_none());
        }
    }
}

/// An approval here that never arrived says that it wasn't sent, as one the
/// connection turned away does, and a new review can be asked for.
#[test]
fn approve_here_that_never_arrived_can_be_reviewed_again() {
    let rows = synthetic([installed(SKILL, "skill", true, None)]);
    let now = now(inventory(&rows));
    let mut attempts = Attempts::default();
    let mut dialog = checked_local(&v1(SKILL), &now, None, SKILL_CASE, "approval");
    let drawn = dialog.drawn(&attempts, &now);
    dialog
        .dispatch(&drawn, &now, &mut attempts, |_| true)
        .unwrap();
    assert!(attempts.apply_answered("approval", no_answer()));
    let again = origin(2, Some("studio-id"));
    assert!(
        dialog
            .check_status_on(&mut attempts, Some(&again))
            .is_some()
    );
    let unknown = json!({"result": {"state": "unknown"}});
    assert!(attempts.status_answered(
        "approval",
        status_reply(Ok(serde_json::to_vec(&unknown).unwrap()))
    ));
    let point = dialog.view(&attempts, &now).point.unwrap();
    assert_eq!(point.label, words::APPROVAL_NOT_SENT);
    assert_eq!(point.act, Some(Act::ReviewAgain));
    assert!(!attempts.get("approval").unwrap().state.unresolved());
}

#[test]
fn approve_here_rechecks_missing_replaced_and_cleared_inventory() {
    let rows = synthetic([installed(SKILL, "skill", true, None)]);
    let before = inventory(&rows);
    let mut replaced = installed(SKILL, "skill", true, None);
    replaced["version"] = json!("2.0.0");
    for fresh in [
        synthetic([]),
        synthetic([replaced]),
        synthetic([installed(SKILL, "skill", false, None)]),
    ] {
        let inventory = Inventory {
            revision: 2,
            ..inventory(&fresh)
        };
        assert!(
            Opened::open_approval(
                acts_on(&v1(SKILL)),
                Noun::Skill,
                studio().clone(),
                Some("Studio".into()),
                &inventory,
                None,
                &Attempts::default(),
            )
            .is_none()
        );
        let (mut dialog, asked) = open(&v1(SKILL), &before, None);
        assert_eq!(
            feed(
                &mut dialog,
                &asked,
                Reply::Read(decoded(&answer(REVIEW, SKILL_CASE))),
                &inventory
            ),
            0
        );
        assert_eq!(
            dialog.ending(),
            Some(&Ending::LocalApproval(
                ApprovalStage::BeforePress,
                ApprovalEnding::Changed
            ))
        );
        let view = dialog.view(&Attempts::default(), &now(inventory));
        assert_eq!(
            (view.heading.as_str(), view.close),
            ("Review for Studio", "Close")
        );
        let point = view.point.unwrap();
        assert_eq!(
            (point.label.as_str(), point.aside.as_deref(), point.act),
            (
                "This review is out of date.",
                Some("Studio now lists a different version. Nothing was approved."),
                None
            )
        );
        assert_no_apply(&mut dialog, inventory);
    }

    let unread = Inventory {
        current: false,
        answer: None,
        revision: 2,
    };
    let (mut dialog, asked) = open(&v1(SKILL), &before, None);
    assert_eq!(
        feed(
            &mut dialog,
            &asked,
            Reply::Read(decoded(&answer(REVIEW, SKILL_CASE))),
            &unread
        ),
        0
    );
    assert_eq!(dialog.ending(), Some(&Ending::Unverified));
    assert_eq!(
        dialog
            .view(&Attempts::default(), &now(unread))
            .point
            .unwrap()
            .act,
        None
    );
}

#[test]
fn approve_here_a_changed_link_is_not_the_same_offer_even_if_the_marks_match() {
    let other = "@example/persona-second-root";
    let rows = |parents: &[&str]| {
        synthetic([
            installed(PERSONA, "persona", true, None),
            installed(FLOW, "flow", true, Some(parents)),
            installed(X, "persona", false, Some(&[PERSONA])),
        ])
    };
    let initial = rows(&[PERSONA, other]);
    let changed = rows(&[X, other]);
    let before = inventory(&initial);
    let current = Inventory {
        revision: 2,
        ..inventory(&changed)
    };
    assert_eq!(
        before.affected_approval(&v1(PERSONA)).unwrap().marked(),
        current.affected_approval(&v1(PERSONA)).unwrap().marked()
    );
    let (mut dialog, asked) = open(&v1(PERSONA), &before, None);
    assert_eq!(
        feed(
            &mut dialog,
            &asked,
            Reply::Read(decoded(&linked_reply())),
            &before
        ),
        1
    );
    assert!(
        dialog
            .poll(&Attempts::default(), &now(current), &mut || panic!(
                "a changed opening cannot prepare again"
            ))
            .is_none()
    );
    assert_eq!(
        dialog.ending(),
        Some(&Ending::LocalApproval(
            ApprovalStage::BeforePress,
            ApprovalEnding::Changed
        ))
    );
    assert_no_apply(&mut dialog, current);
}

#[test]
fn approve_here_refusals_choose_the_local_ending_only_for_the_local_operation() {
    let rows = synthetic([installed(SKILL, "skill", true, None)]);
    let inventory = inventory(&rows);
    for (code, expected, refresh, act) in [
        (
            Code::ReviewIncomplete,
            "Some packages couldn’t be checked.",
            false,
            Some(Act::ReviewAgain),
        ),
        (
            Code::ApprovalNotNeeded,
            "This version no longer needs approval on Studio.",
            true,
            None,
        ),
        (
            Code::CallerForbidden { local_only: true },
            "Open Alfonso Desktop on Studio to approve this version.",
            false,
            None,
        ),
        (
            Code::InvalidParams,
            "Update CortexKit on this computer to review local approvals.",
            false,
            None,
        ),
        (
            Code::UnknownMethod,
            "Update CortexKit on this computer to review local approvals.",
            false,
            None,
        ),
    ] {
        let (mut dialog, asked) = open(&v1(SKILL), &inventory, None);
        assert_eq!(
            feed(
                &mut dialog,
                &asked,
                Reply::Refused(Refusal::Code(code)),
                &inventory
            ),
            0
        );
        assert_eq!(dialog.ending().unwrap().refresh_inventory(), refresh);
        let view = dialog.view(&Attempts::default(), &now(inventory));
        let point = view.point.unwrap();
        assert_eq!(
            (point.label.as_str(), point.act, view.close),
            (expected, act, "Close")
        );
    }
    let attempts = Attempts::default();
    let (mut ordinary, asked) = Opened::open(acts_on(&v1(SKILL)), Noun::Skill, &attempts);
    assert!(asked.is_none());
    assert_unable(&mut ordinary, inventory);
}
