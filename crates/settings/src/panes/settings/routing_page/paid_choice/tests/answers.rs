//! One press of an answer, call by call.

use super::*;

/// The recorded answers: the case, the answer, and the edit it saves.
const ANSWERS: [(&str, bool); 2] = [("after-yes", true), ("after-no", false)];

#[test]
fn one_press_gives_one_answer_for_exactly_this_plan() {
    for (case, on) in ANSWERS {
        let mut rig = Rig::on(page("open"));
        let operation = rig.press(on);
        assert_eq!(operation.kind, KIND);
        let target: Value = serde_json::from_str(&operation.target).unwrap();
        let recorded: Value =
            serde_json::from_str(fixture!("route-settings-page-v1.1/paid-choice.json")).unwrap();
        let params = &recorded[case]["request"]["params"];
        assert_eq!(target["change"], params["change"]);
        assert_eq!(target["base"], params["base"]);
        assert_eq!(rig.face(), Face::Saves { on, check: false });

        // The recorded request goes out, and nothing else.
        let requests = rig.poll();
        let [Request::Page { id, ref query }] = requests[..] else {
            panic!("{requests:?}");
        };
        assert_eq!(serde_json::to_value(query).unwrap(), *params);
        // While it is under way no press gives another answer.
        for other in [true, false] {
            assert_eq!(rig.question.operation(PLAN, other), None);
            assert!(!rig.question.answer(PLAN, other, &operation));
        }
        assert_eq!(rig.poll(), [], "each step goes out once");
        assert!(rig.page(id, Ok(page(case))));

        let requests = rig.poll();
        let [
            Request::Plan {
                id,
                generation: 21,
                ref edits,
            },
        ] = requests[..]
        else {
            panic!("{requests:?}");
        };
        let edit = &reply(case)["edits"][0];
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].path, edit["path"]);
        assert_eq!(edits[0].action, EditAction::Set(edit["set"].clone()));
        assert!(rig.plan(id, plan(case)));
        assert!(!rig.plan(id, plan(case)), "each answer counts once");

        let requests = rig.poll();
        let [Request::Apply { id, ref digest }] = requests[..] else {
            panic!("{requests:?}");
        };
        assert_eq!(digest, DIGEST);
        assert_eq!(rig.poll(), []);
        assert!(rig.question.applied(id, ApplyAnswer::Applied));
        assert_eq!(rig.question.take_finished(), Some((PLAN.into(), on)));
        assert_eq!(rig.question.take_finished(), None);
        assert!(!rig.question.open(PLAN), "it is no longer asked");
        // The settings are read at once, though the last read was just now.
        let id = rig.read();
        assert!(rig.page(id, Ok(saved_as(case))));
        assert_eq!(rig.poll(), []);
    }
}

/// `case` with something more in the reply than its answer.
fn with_more(case: &str, more: impl Fn(&mut Value)) -> Page {
    let mut reply = reply(case);
    more(&mut reply);
    decoded(&reply)
}

fn push(reply: &mut Value, pointer: &str, value: Value) {
    let rows = reply.pointer_mut(pointer).expect(pointer);
    rows.as_array_mut().unwrap().push(value);
}

#[test]
fn nothing_else_in_the_edits_is_ever_saved() {
    let base = page("after-yes").base;
    for (case, on) in ANSWERS {
        let edits = only_the_answer(&page(case), &base, PLAN, on);
        assert_eq!(edits.map(|edits| edits.len()), Some(1), "{case}");
        // The other answer, and the same one for another plan.
        assert_eq!(only_the_answer(&page(case), &base, PLAN, !on), None);
        assert_eq!(only_the_answer(&page(case), &base, "example", on), None);
        // On other settings than the ones the press was made on.
        let mut other = base.clone();
        other.generation += 1;
        assert_eq!(only_the_answer(&page(case), &other, PLAN, on), None);

        let keep_free = json!({"kind": "keep_free", "plan": PLAN, "before": 0, "after": 20});
        let other_plan =
            json!({"kind": "paid_automatic", "plan": "other", "before": false, "after": on});
        let other_model = json!({"kind": "rule", "target": {"model": "other/model"},
            "task": "prefrontal.mason", "before": "named", "after": "automatic"});
        let whole_plan = json!({"kind": "rule", "target": {"plan": "other"},
            "task": "prefrontal.mason", "before": "named", "after": "automatic"});
        let stricter = json!({"kind": "rule", "target": {"model": "example-ai/nova"},
            "task": "prefrontal.mason", "before": "automatic", "after": "never"});
        let edit = |path: &str| json!({"layer": "user", "module_id": "striatum", "path": path, "set": true});
        for (at, row) in [
            ("/changes/settings", keep_free),
            ("/changes/settings", other_plan),
            ("/changes/rules", other_model),
            ("/changes/rules", whole_plan),
            ("/changes/rules", stricter),
            (
                "/changes/other",
                json!({"path": "/retention/days", "before": 1, "after": 2}),
            ),
            ("/edits", edit("/providers/other/pin_only")),
            ("/edits", edit("/providers/example-ai-2/pin_only")),
            ("/edits", edit("/providers")),
            ("/edits", edit("/quality_at_100")),
            (
                "/edits",
                json!({"layer": "fleet", "module_id": "striatum",
                    "path": "/providers/example-ai/pin_only", "set": true}),
            ),
        ] {
            let page = with_more(case, |reply| push(reply, at, row.clone()));
            assert_eq!(only_the_answer(&page, &base, PLAN, on), None, "{at} {row}");
        }
        // An edit that no change names.
        let page = with_more(case, |reply| reply["changes"]["settings"] = json!([]));
        assert_eq!(only_the_answer(&page, &base, PLAN, on), None);
    }
}

#[test]
fn who_would_take_which_job_then_is_no_reason_to_refuse_an_answer() {
    let page = with_more("after-yes", |reply| {
        reply["changes"]["complete"] = json!(false);
        reply["changes"]["unknown"] = json!(["job_counts_unavailable"]);
        reply["changes"]["chat"]["added"] = json!(["example-ai/nova"]);
        let warning = json!({"code": "uses_paid_key", "task": "prefrontal.mason"});
        push(reply, "/changes/warnings", warning);
    });
    assert!(only_the_answer(&page, &page.base, PLAN, true).is_some());
}

#[test]
fn edits_with_anything_more_end_the_answer_before_a_plan() {
    let mut rig = Rig::on(page("open"));
    rig.press(true);
    let [Request::Page { id, .. }] = rig.poll()[..] else {
        panic!("routing works out the answer");
    };
    let more = with_more("after-yes", |reply| {
        push(reply, "/changes/other", json!({"path": "/retention"}));
    });
    assert!(rig.page(id, Ok(more)));
    assert_eq!(rig.note(false), &Note::Changed);
    // Only the settings are read, for the person's next try.
    let id = rig.read();
    assert!(rig.page(id, Ok(page("open"))));
    assert_eq!(rig.note(true), &Note::Changed);
    assert_eq!(rig.poll(), []);
}

/// The plan Subconscious makes for a yes on a computer whose settings say
/// nothing of any plan yet, as on every new one: the defaults of the entry
/// that is made, and the list of plans, which was empty.
fn first_entry() -> PlanView {
    let set = plan("after-yes");
    let entry = format!("/providers/{PLAN}");
    let default = |name: &str, value: Value| {
        row(
            "striatum",
            None,
            &format!("{entry}/{name}"),
            (None, "default"),
            (Some(value), "default"),
        )
    };
    let rows = [
        row(
            "striatum",
            None,
            "/providers",
            (Some(json!({})), "default"),
            (
                Some(json!({PLAN: {
                    "accounts": {"metered_fallback": false},
                    "banked_resets": "automatic",
                    "keep_free_percent": 0.0,
                    "pin_only": false,
                    "prompt_cache": true
                }})),
                "default",
            ),
        ),
        default("accounts/metered_fallback", json!(false)),
        default("banked_resets", json!("automatic")),
        default("keep_free_percent", json!(0.0)),
        default("prompt_cache", json!(true)),
    ];
    let mut made = Synthetic::for_key(&DraftKey::new("striatum", Level::User))
        .fields(json!(rows))
        .plan(DIGEST);
    made.fields.insert(3, set.fields[0].clone());
    made
}

#[test]
fn the_first_answer_on_a_computer_is_saved() {
    let first = first_entry();
    // Another plan's settings were there already.
    let mut second = first_entry();
    second.fields.remove(0);
    // The entry was there, and empty.
    let mut empty = first_entry();
    empty.fields[0].path = format!("/providers/{PLAN}");
    empty.fields[0].new = Some(empty.fields[0].new.as_ref().unwrap()[PLAN].clone());
    for plan in [first, second, empty] {
        let mut rig = Rig::on(page("open"));
        let id = rig.worked_out("after-yes", true);
        assert!(rig.plan(id, plan));
        assert!(matches!(
            rig.poll()[..],
            [Request::Apply { ref digest, .. }] if digest == DIGEST
        ));
    }
}

/// Nothing hides behind the rows a first entry brings.
#[test]
fn a_first_entry_that_brings_anything_else_is_given_back() {
    let changed = |change: fn(&mut PlanView)| {
        let mut plan = first_entry();
        change(&mut plan);
        plan
    };
    let plans = [
        // The list held something before.
        changed(|plan| plan.fields[0].old = Some(json!({"other": {"pin_only": true}}))),
        // It holds more than the other rows say, or something else.
        changed(|plan| plan.fields[0].new.as_mut().unwrap()["other"] = json!({"pin_only": false})),
        changed(|plan| {
            plan.fields[0].new.as_mut().unwrap()[PLAN]["banked_resets"] = json!("never");
        }),
        // A setting that somebody wrote, or that had a value.
        changed(|plan| plan.fields[2].new_source = Some("user".into())),
        changed(|plan| plan.fields[2].old = Some(json!("never"))),
        // A default of another plan, and of something else entirely.
        changed(|plan| plan.fields[2].path = "/providers/other/banked_resets".into()),
        changed(|plan| plan.fields[2].path = "/paid_keys".into()),
        changed(|plan| plan.fields[0].path = "/models".into()),
        // Everything but the answer.
        changed(|plan| {
            plan.fields.remove(3);
        }),
    ];
    for (at, plan) in plans.into_iter().enumerate() {
        let mut rig = Rig::on(page("open"));
        let id = rig.worked_out("after-yes", true);
        assert!(rig.plan(id, plan));
        assert_eq!(rig.note(false), &Note::PlanDiffers, "plan {at}");
    }
}

#[test]
fn a_plan_that_does_anything_else_is_given_back() {
    let other_value = {
        let mut plan = plan("after-yes");
        plan.fields[0].new = Some(json!(true));
        plan
    };
    let other_module = {
        let mut plan = plan("after-yes");
        plan.fields[0].module_id = "prefrontal".into();
        plan
    };
    let more = {
        let mut plan = plan("after-yes");
        let mut row = plan.fields[0].clone();
        row.path = "/providers/other/pin_only".into();
        plan.fields.push(row);
        plan
    };
    let nothing = {
        let mut plan = plan("after-yes");
        plan.fields.clear();
        plan
    };
    for plan in [other_value, other_module, more, nothing] {
        let mut rig = Rig::on(page("open"));
        let id = rig.worked_out("after-yes", true);
        assert!(rig.plan(id, plan));
        assert_eq!(rig.note(false), &Note::PlanDiffers);
        let requests = rig.poll();
        assert!(
            matches!(&requests[..], [Request::Discard { digest }, Request::Page { .. }] if digest == DIGEST),
            "{requests:?}"
        );
    }

    // One that another place shows to the person is that place's.
    let mut rig = Rig::on(page("open"));
    let id = rig.worked_out("after-yes", true);
    let asked = Cell::new(false);
    let answer = PlanAnswer::Plan(Box::new(plan("after-yes")));
    assert!(rig.question.planned(id, answer, |digest| {
        asked.set(digest == DIGEST);
        true
    }));
    assert!(asked.get());
    assert!(matches!(rig.poll()[..], [Request::Page { .. }]));
}

#[test]
fn an_answer_that_ends_early_says_why_and_can_be_given_again() {
    type End = fn(&mut Rig);
    let cases: [(End, Note); 6] = [
        (
            |rig| {
                let id = rig.worked_out("after-yes", true);
                rig.question.planned(id, PlanAnswer::Changed, |_| false);
            },
            Note::Changed,
        ),
        (
            |rig| {
                let id = rig.worked_out("after-yes", true);
                rig.question.planned(id, PlanAnswer::Lost, |_| false);
            },
            Note::NoAnswer,
        ),
        (
            |rig| {
                let id = rig.planned("after-yes", true);
                rig.question.applied(id, ApplyAnswer::Declined);
            },
            Note::Declined,
        ),
        (
            |rig| {
                let id = rig.planned("after-yes", true);
                rig.question.applied(id, ApplyAnswer::Changed);
            },
            Note::Changed,
        ),
        (
            |rig| {
                rig.press(true);
                let [Request::Page { id, .. }] = rig.poll()[..] else {
                    panic!("routing works out the answer");
                };
                rig.page(id, Err(Failure::SettingsChanged(None)));
            },
            Note::Changed,
        ),
        (
            |rig| {
                rig.press(true);
                let [Request::Page { id, .. }] = rig.poll()[..] else {
                    panic!("routing works out the answer");
                };
                rig.page(id, Err(Failure::Unreachable));
            },
            Note::NoAnswer,
        ),
    ];
    for (at, (end, note)) in cases.into_iter().enumerate() {
        let mut rig = Rig::on(page("open"));
        end(&mut rig);
        assert_eq!(rig.note(false), &note, "{at}");
        assert_eq!(rig.question.take_finished(), None);
        let read = rig.poll().into_iter().find_map(|request| match request {
            Request::Page { id, .. } => Some(id),
            _ => None,
        });
        assert!(rig.page(read.expect("a read"), Ok(page("open"))));
        assert_eq!(rig.note(true), &note, "{at}");
        rig.press(false);
    }
}

#[test]
fn a_lost_answer_is_looked_up_once_and_never_sent_again() {
    let lost = || {
        let mut rig = Rig::on(page("open"));
        let id = rig.planned("after-yes", true);
        assert!(rig.question.applied(id, ApplyAnswer::Lost));
        assert_eq!(rig.face(), Face::Checks);
        let id = rig.read();
        assert_eq!(rig.poll(), [], "one read");
        (rig, id)
    };
    // It had arrived.
    let (mut rig, id) = lost();
    assert!(rig.page(id, Ok(saved_as("after-yes"))));
    assert_eq!(rig.question.take_finished(), Some((PLAN.into(), true)));

    // It hadn't: the buttons are back, and nothing goes by itself.
    let (mut rig, id) = lost();
    assert!(rig.page(id, Ok(page("open"))));
    assert_eq!(rig.question.take_finished(), None);
    assert_eq!(rig.note(true), &Note::NoAnswer);
    rig.clock = 100.;
    assert_eq!(rig.poll(), []);

    // The read failed too.
    let (mut rig, id) = lost();
    assert!(rig.page(id, Err(Failure::Unreachable)));
    assert_eq!(rig.note(false), &Note::CantTell);
}

#[test]
fn a_connection_that_ends_tells_a_sent_apply_from_one_that_never_left() {
    // The plan was made, and its apply not sent.
    let mut rig = Rig::on(page("open"));
    let id = rig.worked_out("after-yes", true);
    assert!(rig.plan(id, plan("after-yes")));
    let (now, link) = (rig.now(), rig.question.link);
    assert!(rig.question.poll(now, false, link, Some(true)).changed);
    assert_eq!(rig.note(true), &Note::LinkChanged);

    // The apply was sent: what became of it is asked on the next one.
    let mut rig = Rig::on(page("open"));
    let id = rig.planned("after-yes", true);
    assert!(rig.question.poll(now, false, link, Some(true)).changed);
    assert_eq!(rig.face(), Face::Checks);
    assert!(!rig.question.applied(id, ApplyAnswer::Applied));
    let turn = rig.question.poll(now, true, link, None);
    assert_eq!(turn.requests, [], "routing isn't known to be there yet");
    let id = rig.read();
    assert!(rig.page(id, Ok(saved_as("after-yes"))));
    assert_eq!(rig.question.take_finished(), Some((PLAN.into(), true)));
}

#[test]
fn a_locked_plan_takes_no_answer() {
    let rig = Rig::on(with(
        "open",
        "/paid_choice/plans/0/locked",
        json!("set_for_all_computers"),
    ));
    assert!(rig.question.open(PLAN));
    assert_eq!(rig.question.operation(PLAN, true), None);
    let off = Face::Asks {
        ready: false,
        note: None,
    };
    assert_eq!(rig.face(), off);
}

#[test]
fn a_plan_that_says_nothing_to_approve_or_leaves_a_part_out_is_not_applied() {
    for kind in ["nothing_to_approve", "waiting_modules"] {
        let mut plan = plan("after-yes");
        if kind == "nothing_to_approve" {
            plan.nothing_to_approve = true;
        } else {
            plan.waiting_modules = vec![crate::wire::settings::WaitingModule {
                module_id: "occipital".into(),
                state: "off".into(),
                message: "Chat Views is off, so its changed settings wait until it runs again."
                    .into(),
            }]
            .into();
        }
        let mut rig = Rig::on(page("open"));
        let id = rig.worked_out("after-yes", true);
        assert!(rig.plan(id, plan));
        assert_eq!(rig.note(false), &Note::PlanDiffers, "{kind}");
        let requests = rig.poll();
        assert!(
            matches!(&requests[..], [Request::Discard { digest }, Request::Page { .. }] if digest == DIGEST),
            "{kind}: only discarded, never applied: {requests:?}"
        );
    }
}
