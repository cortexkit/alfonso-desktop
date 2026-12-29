use super::*;
use alfonso_core::wire::{
    asks,
    computers::{Device, Inventory},
    hire::Decision,
    projects,
    snapshot::Update,
};
use serde_json::json;

use crate::dialog::one_holder::{By, Held};
use crate::panes::ask_dialog::{self, proposal};
use crate::source::connection::testing::LinkControl;
use crate::source::reach::fake::Recorder;

const SHED: &str = "shed";

fn open_from_card(s: &mut App, tx: &mut Tx) -> Review {
    let list = json!({"result":[{
        "requestID":"hire-here-or-there","askerAgentID":"filing-head","askedAt":10,
        "question":"Hire Triage?","hireDecision":{
            "action":"hire","name":"Triage","persona":"swe-head",
            "placement":{"hire":true,"project_id":"same-project-id"},
            "harness":"opencode2","model":{"provider":"anthropic","model":"claude-opus-4-7"},
            "purpose":"Triage bugs",
            "start_folder":"/old"
        }
    }]});
    let (rows, _) = asks::pending(list.to_string().as_bytes()).unwrap();
    let id = rows[0].ask.id.clone();
    let Some(Decision::Hire(proposed)) = rows[0].ask.hire.clone() else {
        panic!("expected a hire proposal");
    };
    s.model.asks.push(rows[0].ask.clone());
    s.data
        .asks
        .apply_there(SHED, Update::All { rows, at: None });
    proposal::full_listing(&mut s.data, Some(SHED));
    let which = s.windows.id_of(tx.window_key());
    assert!(ask_dialog::open(s, By::Itself(which), &id));
    let review = proposal::review_for_test(s, which).expect("the opened proposal review");
    assert!(matches!(review.at.place, WritePlace::Paired { .. }));
    open_reviewed_change(
        s,
        review.clone(),
        &proposed,
        Head {
            id: "filing-head".into(),
            name: "Filing head".into(),
        },
        vec![],
        tx,
    );
    let dialog = s.windows.get(which).dialog.as_ref().unwrap();
    assert_eq!(dialog.held(), Some(Held::Ask(review.key.clone())));
    assert_eq!(opened(s, which).unwrap().opening(), review.opening);
    review
}

fn take_replies(s: &mut App, link: &LinkControl, count: usize) -> Vec<Reply> {
    // A wake can be left over from an earlier read. Wait for the replies
    // themselves so a spare wake cannot stand in for the new enumeration.
    for _ in 0..16 {
        s.live
            .as_ref()
            .unwrap()
            .take(&mut s.data, &mut s.chat_files);
        if s.data.agent_dialogs.replies.len() >= count {
            break;
        }
        link.wait_for_wake();
    }
    assert_eq!(
        s.data.agent_dialogs.replies.len(),
        count,
        "the paired metadata replies reached the form"
    );
    std::mem::take(&mut s.data.agent_dialogs.replies)
        .into_iter()
        .map(|reply| {
            let crate::source::agent_dialogs::Reply::Hire(reply) = reply else {
                panic!("expected a hire metadata reply");
            };
            *reply
        })
        .collect()
}

#[test]
fn a_covered_form_only_receives_its_folder_list_in_its_own_window() {
    let mut rt = crate::screen_tests::window_of((1400., 1000.));
    rt.update(|s, _| s.open_test_window("other"));
    rt.set_window_key(Some("other"));
    rt.update(|s, tx| {
        let which = s.windows.id_of(tx.window_key());
        s.data.scene_paired(SHED);
        let review = open_from_card(s, tx);
        let token = opened_mut(s, which)
            .unwrap()
            .paired_calls()
            .into_iter()
            .find(|(_, call)| matches!(call, Call::Enumerate))
            .unwrap()
            .0;
        let listing = projects::paired_listing(
            br#"{"result":{"projects":[{
            "projectId":"same-project-id","name":"Covered project","roots":["/old"],
            "rootRecords":[{"root":"/old","approval":{"state":"approved"}}]
        }]}}"#,
        )
        .unwrap();
        let window = s.windows.get_mut(which);
        let form = window.dialog.take().unwrap();
        window.covered_dialogs.push((form, None));
        s.data
            .agent_dialogs
            .replies
            .push(crate::source::agent_dialogs::Reply::Hire(Box::new(Reply {
                opening: token,
                answer: Answer::Enumerated(Ok(listing)),
            })));
        assert_ne!(
            held_opening(s, which, &review.opening)
                .unwrap()
                .form
                .place
                .name,
            "Covered project"
        );
    });
    rt.set_window_key(None);
    rt.update(|s, tx| {
        crate::dialog::poll_agent_dialogs(s, tx);
        assert_eq!(
            s.data.agent_dialogs.replies.len(),
            1,
            "the other window must not take the reply"
        );
    });
    rt.set_window_key(Some("other"));
    rt.update(|s, tx| {
        crate::dialog::poll_agent_dialogs(s, tx);
        assert!(s.data.agent_dialogs.replies.is_empty());
        let window = s.windows.get_mut(tx.window_key());
        *window.dialog = window.covered_dialogs.pop().map(|(form, _)| form);
        assert_eq!(
            opened(s, tx.window_key()).unwrap().form.place.name,
            "Covered project"
        );
    });
}

#[test]
fn paired_form_ignores_retired_replies_when_a_selector_is_picked_again() {
    use alfonso_core::wire::{agent_configuration, agent_details};

    fn tokens(calls: &[(String, Call)]) -> (&str, &str) {
        let token = |selector: fn(&Call) -> bool| {
            calls
                .iter()
                .find(|(_, call)| selector(call))
                .unwrap()
                .0
                .as_str()
        };
        (
            token(|call| matches!(call, Call::Models(_))),
            token(|call| matches!(call, Call::Preview(_))),
        )
    }

    fn preview(opening: &str, id: &str, served: &str) -> Reply {
        let body =
            json!({"result":{"persona":{"id":served},"capabilities":[],"skills":[],"flows":[]}});
        Reply {
            opening: opening.into(),
            answer: Answer::Preview(
                id.into(),
                agent_configuration::configuration(body.to_string().as_bytes()),
            ),
        }
    }

    let mut rt = crate::screen_tests::window_of((1400., 1000.));
    rt.update(|s, tx| {
        let which = s.windows.id_of(tx.window_key());
        s.data.scene_paired(SHED);
        open_from_card(s, tx);
        let first = opened_mut(s, which).unwrap().paired_calls();
        let personas = first.iter().find(|(_, call)| matches!(call, Call::Personas)).unwrap().0.clone();
        let choices = agent_details::persona_choices_reply(Ok(br#"{"result":{"choices":[
            {"id":"swe-head","title":"SWE head","source":{"kind":"builtin"},"description":"","selectable":true},
            {"id":"tester","title":"Tester","source":{"kind":"builtin"},"description":"","selectable":true}
        ]}}"#.to_vec()));
        assert!(answered(s, which, Reply { opening: personas, answer: Answer::Personas(choices) }, tx));
        assert!(opened_mut(s, which).unwrap().paired_calls().is_empty(), "the installed built-in is the same selector");

        opened_mut(s, which).unwrap().form.pick_harness(1);
        take_persona(s, PersonaAt::Choice(1), tx);
        let second = opened_mut(s, which).unwrap().paired_calls();
        assert_eq!(second.len(), 2);
        opened_mut(s, which).unwrap().form.pick_harness(0);
        take_persona(s, PersonaAt::Choice(0), tx);
        let third = opened_mut(s, which).unwrap().paired_calls();
        assert_eq!(third.len(), 2);
        assert_ne!(tokens(&first), tokens(&third));
        let (old_models, old_preview) = tokens(&first);
        assert!(!answered(s, which, Reply {
            opening: old_models.into(),
            answer: Answer::Models("opencode2".into(), Err("retired".into())),
        }, tx));
        assert!(!answered(s, which, preview(old_preview, "swe-head", "swe-head"), tx));
        let (_, current_preview) = tokens(&third);
        assert!(answered(s, which, preview(current_preview, "swe-head", "tester"), tx));
        assert!(matches!(opened(s, which).unwrap().form.made_of(), rules::MadeOf::Words(_, _)),
            "the response is not authority for a different persona's details");
        assert!(opened_mut(s, which).unwrap().paired_calls().is_empty());
    });
}

fn recorded_choices(paired: &Recorder) {
    paired.reply(
        "enumerate",
        br#"{"result":{"projects":[{
        "projectId":"same-project-id","name":"Paired project","roots":["/old","/other"],
        "rootRecords":[{"root":"/old","approval":{"state":"approved"}},
                       {"root":"/other","approval":{"state":"approved"}}]
    }]}}"#,
    );
    paired.reply(
        "agent.persona_choices",
        br#"{"result":{"choices":[{
        "id":"swe-head","title":"Paired SWE head","source":{"kind":"builtin"},
        "description":"","selectable":true
    }]}}"#,
    );
    paired.reply(
        "route.head_choices",
        br#"{"result":{"catalog_version":"1",
        "runner_module":"thalamus-harness","models":[{
            "provider":"anthropic","model":"claude-opus-4-7","service_tiers":["standard"]
        }]}}"#,
    );
    paired.reply(
        "agent.configuration",
        br#"{"result":{
        "persona":{"id":"swe-head"},"capabilities":[],"flows":[],"skills":[]
    }}"#,
    );
}

#[test]
fn paired_form_stays_on_the_filing_link_until_it_is_lost() {
    let mut rt = crate::screen_tests::window_of((1400., 1000.));
    let paired = Recorder::new();
    let here = Recorder::new();
    let (live, link) = LinkControl::start();
    live.stand_in_here(here.conn("here"));
    recorded_choices(&paired);
    rt.update(|s, tx| {
        let which = s.windows.id_of(tx.window_key());
        *s.windows.get_mut(which).gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        *s.live = Some(live);
        s.data.agent_dialogs.calls =
            Some(Box::new(|_, _| panic!("paired facts must not read Here")));
        s.data
            .computer_bindings
            .resolve([(SHED.into(), paired.link())]);
        s.data.projects.registry = Some(
            projects::listing(
                br#"{"result":{"projects":[{
            "projectId":"same-project-id","name":"Decoy project","rootless":true
        }]}}"#,
            )
            .unwrap(),
        );
        let review = open_from_card(s, tx);
        assert!(
            !wants_registry(s),
            "a paired form must not wait on the local registry"
        );
        assert!(!follow_folders(s, which));
        assert_eq!(
            opened(s, which)
                .unwrap()
                .form
                .place
                .head
                .as_ref()
                .unwrap()
                .id,
            "filing-head"
        );
        assert!(poll_paired(s, which));
        assert!(!poll_paired(s, which));

        let window = s.windows.get_mut(which);
        let form = window.dialog.take().unwrap();
        window.covered_dialogs.push((form, None));
        assert!(!poll_paired(s, which), "a covered form cannot start a read");
        let replies = take_replies(s, &link, 4);
        for reply in replies {
            assert_eq!(covered_sender(s, &reply.opening), Some(which));
            assert!(answered(s, which, reply, tx));
        }
        let window = s.windows.get_mut(which);
        *window.dialog = window.covered_dialogs.pop().map(|(form, _)| form);
        let form = opened(s, which).unwrap();
        assert_eq!(form.form.place.name, "Paired project");
        assert!(form.ready());
        assert!(matches!(form.form.made_of(), rules::MadeOf::Read(_)));
        assert!(
            !poll_paired(s, which),
            "settled selectors don't read again on uncover"
        );

        paired.replace_reply_when(
            "enumerate",
            json!({}),
            br#"{"result":{"projects":[{
            "projectId":"same-project-id","name":"Paired project","roots":["/other"],
            "rootRecords":[{"root":"/other","approval":{"state":"approved"}}]
        }]}}"#,
        );
        open_folders(s, tx);
        assert!(opened(s, which).unwrap().form.choosing_folder().is_none());
        assert!(poll_paired(s, which));
        for reply in take_replies(s, &link, 1) {
            assert!(answered(s, which, reply, tx));
        }
        let form = &opened(s, which).unwrap().form;
        assert!(
            form.choosing_folder().is_some(),
            "a current read offers the remaining folder"
        );
        assert_eq!(form.paired_folder_row().unwrap().value, Some("/old"));
        assert!(!form.folder_choices()[0].picked);

        assert!(close_folders(s, tx));
        avatar::open(s, tx);
        let first_picker = avatar::guard(opened(s, which).unwrap());
        assert!(first_picker(s, tx));
        (avatar::ACTIONS.cancel)(s, tx);
        avatar::open(s, tx);
        assert!(
            !first_picker(s, tx),
            "a captured action cannot use the next picker"
        );
        let current_picker = avatar::guard(opened(s, which).unwrap());
        assert!(current_picker(s, tx));
        s.data.computer_bindings.resolve([]);
        assert!(
            !current_picker(s, tx),
            "losing the filing link invalidates captured actions immediately"
        );
        (avatar::ACTIONS.use_it)(s, tx);
        assert!(opened(s, which).unwrap().choosing.is_some());
        (avatar::ACTIONS.cancel)(s, tx);
        assert!(opened(s, which).unwrap().choosing.is_none());

        assert!(maintain_changed(s, which));
        assert_eq!(opened(s, which).unwrap().stale(s), Some(REOPEN));
        assert_eq!(opened(s, which).unwrap().opening(), review.opening);
        assert!(!poll_paired(s, which));
        assert!(!follow_folders(s, which));
        assert!(!wants_registry(s));
        open_folders(s, tx);
        choose_folder(s, 0, tx);
        assert_eq!(
            opened(s, which)
                .unwrap()
                .form
                .paired_folder_row()
                .unwrap()
                .value,
            Some("/old")
        );
        assert!(here.asked().is_empty());
        let mut methods: Vec<_> = paired.asked().into_iter().map(|call| call.method).collect();
        methods.sort();
        assert_eq!(
            methods,
            [
                "agent.configuration",
                "agent.persona_choices",
                "enumerate",
                "enumerate",
                "route.head_choices"
            ]
        );
    });
}

fn dispatch_window() -> (rune::Runtime<App>, LinkControl, std::sync::Arc<Recorder>) {
    let mut rt = crate::screen_tests::window_of((1400., 1000.));
    let paired = Recorder::new();
    let (live, link) = LinkControl::start();
    recorded_choices(&paired);
    rt.update(|s, tx| {
        let which = s.windows.id_of(tx.window_key());
        *s.windows.get_mut(which).gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        *s.live = Some(live);
        s.data.agent_dialogs.calls =
            Some(Box::new(|_, _| panic!("a paired hire must not call Here")));
        s.data.computers.inventory = Some(Inventory {
            fingerprint: None,
            name: None,
            unpaired_hub: None,
            local_network_refused: false,
            devices: vec![Device {
                fingerprint: SHED.into(),
                name: Some("Shed".into()),
                platform: None,
                class: "computer".into(),
                trust: None,
                tunnel: "established".into(),
                carrier: None,
                last_seen: None,
                shares: None,
                remote_pairing: None,
                vault_held: None,
                pairing_release_build: None,
                proof: None,
                hub_conflict: None,
                ..Device::default()
            }],
            ..Inventory::default()
        });
        s.data
            .computer_bindings
            .resolve([(SHED.into(), paired.link())]);
        crate::source::agent_dialogs::details::offers::earlier_programs(&mut s.data, SHED);
        open_from_card(s, tx);
        assert!(poll_paired(s, which));
        drain(s, &link, which, 4, tx);
        observe_dispatch(s, which);
        assert!(dispatch_control(s, opened(s, which).unwrap(), false).is_some());
    });
    crate::gate::take_authorized();
    (rt, link, paired)
}

fn drain(s: &mut App, link: &LinkControl, which: WindowId, count: usize, tx: &mut Tx) {
    for reply in take_replies(s, link, count) {
        proposal::answer_received(&mut s.data, &reply);
        assert!(answered(s, which, reply, tx));
    }
}

fn start(s: &mut App, tx: &mut Tx, retry: bool) {
    let control = dispatch_control(s, opened(s, tx.window_key()).unwrap(), retry)
        .expect("the draft offers this action");
    control.activate(s, tx);
    assert!(opened(s, tx.window_key()).unwrap().checking());
    assert!(
        crate::gate::take_authorized().is_empty(),
        "the read has not spent the press"
    );
}

#[test]
fn paired_hire_checks_before_spending_and_retries_only_the_identical_request() {
    let (mut rt, link, paired) = dispatch_window();
    paired.reply(
        "agent.hire",
        br#"{"result":{"state":"failed","step":"start","code":"folder_missing"}}"#,
    );
    rt.update(|s, tx| {
        let which = s.windows.id_of(tx.window_key());
        start(s, tx, false);
        drain(s, &link, which, 1, tx);
        assert_eq!(crate::gate::take_authorized().len(), 1);
        drain(s, &link, which, 1, tx);
        assert_eq!(
            paired
                .asked()
                .iter()
                .filter(|call| call.method == "enumerate")
                .count(),
            2
        );
        assert!(observe_dispatch(s, which));
        paired.replace_reply_when(
            "agent.hire",
            json!({}),
            br#"{"result":{"state":"refused","code":"model_not_offered"}}"#,
        );
        start(s, tx, true);
        drain(s, &link, which, 1, tx);
        assert_eq!(crate::gate::take_authorized().len(), 1);
        drain(s, &link, which, 1, tx);
        observe_dispatch(s, which);
        let held = opened(s, which).unwrap();
        let Page::Making(making) = &held.page else {
            panic!("retry refusal must keep Making");
        };
        assert_eq!(
            making.proposal_outcome(),
            Some(ProposalHireOutcome::Unconfirmed)
        );
        assert!(dispatch_control(s, held, true).is_some());
    });
    let writes: Vec<_> = paired
        .asked()
        .into_iter()
        .filter(|call| call.write)
        .collect();
    assert_eq!(writes.len(), 2);
    assert!(writes.iter().all(|call| call.method == "agent.hire"));
    assert_eq!(writes[0].params, writes[1].params);
    assert_eq!(writes[0].params["proposal"], "hire-here-or-there");
    assert_eq!(writes[0].params["start_folder"], "/old");
    assert!(writes[0].params["request_key"].is_string());
    assert_eq!(
        paired
            .asked()
            .iter()
            .filter(|call| call.method == "enumerate")
            .count(),
        3
    );
    assert_eq!(
        paired
            .asked()
            .iter()
            .filter(|call| call.method == "route.head_choices")
            .count(),
        1
    );
}

#[test]
fn paired_hire_does_not_spend_a_press_after_the_selected_folder_disappears() {
    let (mut rt, link, paired) = dispatch_window();
    paired.replace_reply_when(
        "enumerate",
        json!({}),
        br#"{"result":{"projects":[{
        "projectId":"same-project-id","name":"Paired project","roots":["/other"],
        "rootRecords":[{"root":"/other","approval":{"state":"approved"}}]
    }]}}"#,
    );
    rt.update(|s, tx| {
        let which = s.windows.id_of(tx.window_key());
        start(s, tx, false);
        drain(s, &link, which, 1, tx);
        assert!(
            crate::gate::take_authorized().is_empty(),
            "a disappeared folder must not spend the press"
        );
        let held = opened(s, which).unwrap();
        let row = held.form.paired_folder_row().unwrap();
        assert_eq!(row.value, Some("/old"));
        assert!(row.warning);
        assert!(held.on_form());
    });
    assert!(paired.asked().iter().all(|call| !call.write));
}

#[test]
fn a_reconnected_proposer_cannot_take_a_hire_held_for_the_previous_link() {
    let (mut rt, link, paired) = dispatch_window();
    let replacement = Recorder::new();
    rt.update(|s, tx| {
        let which = s.windows.id_of(tx.window_key());
        start(s, tx, false);
        let replies = take_replies(s, &link, 1);
        assert_eq!(replies.len(), 1);
        s.data.computer_bindings.resolve([]);
        s.data
            .computer_bindings
            .resolve([(SHED.into(), replacement.link())]);
        for reply in replies {
            answered(s, which, reply, tx);
        }
        assert!(crate::gate::take_authorized().is_empty());
        let form = opened(s, which).unwrap();
        assert!(form.on_form());
        assert!(dispatch_control(s, form, false).is_none());
    });
    assert_eq!(
        paired
            .asked()
            .iter()
            .filter(|call| call.method == "enumerate")
            .count(),
        2
    );
    assert!(paired.asked().iter().all(|call| !call.write));
    assert!(replacement.asked().is_empty());
}

#[test]
fn restored_text_and_a_late_folder_reply_never_reuse_the_old_press() {
    let (mut rt, link, paired) = dispatch_window();
    rt.update(|s, tx| {
        let which = s.windows.id_of(tx.window_key());
        let control = dispatch_control(s, opened(s, which).unwrap(), false).unwrap();
        let held = opened_mut(s, which).unwrap();
        let old = std::mem::replace(&mut held.name.text, "Edited".into());
        held.changed_material();
        held.name.text = old;
        held.changed_material();
        observe_dispatch(s, which);
        control.activate(s, tx);
        assert!(
            !opened(s, which).unwrap().checking(),
            "the restored name is a new revision"
        );
        start(s, tx, false);
        s.gate_clock += 11.;
        poll(s, tx);
        let held = opened(s, which).unwrap();
        assert_eq!(held.form.paired_folder_row().unwrap().note, CHECK_EXPIRED);
        assert!(
            dispatch_control(s, held, false).is_some(),
            "expiry restores Hire"
        );
        for reply in take_replies(s, &link, 1) {
            assert!(!answered(s, which, reply, tx));
        }
        assert!(crate::gate::take_authorized().is_empty());
    });
    assert_eq!(
        paired
            .asked()
            .iter()
            .filter(|call| call.method == "enumerate")
            .count(),
        2
    );
    assert!(paired.asked().iter().all(|call| !call.write));
}

#[test]
fn a_changed_hire_receipt_survives_withdrawal_but_never_enters_a_replacement_form() {
    for close in [false, true] {
        let (mut rt, link, paired) = dispatch_window();
        paired.reply(
            "agent.hire",
            br#"{"result":{"state":"started","agent_id":"new-agent"}}"#,
        );
        rt.update(|s, tx| {
            let which = s.windows.id_of(tx.window_key());
            start(s, tx, false);
            drain(s, &link, which, 1, tx);
            assert_eq!(crate::gate::take_authorized().len(), 1);
            s.data.asks.apply_there(
                SHED,
                Update::All {
                    rows: vec![],
                    at: None,
                },
            );
            proposal::full_listing(&mut s.data, Some(SHED));
            assert_eq!(opened(s, which).unwrap().stale(s), Some(CLOSED));
            if close {
                s.close_dialog(which);
                let form = Opened::new(
                    s,
                    Place::cto("new-workspace", "Another workspace", None),
                    0,
                    None,
                );
                show(s, form, tx);
            }
            for reply in take_replies(s, &link, 1) {
                assert_eq!(answered(s, which, reply, tx), !close);
            }
            match &opened(s, which).unwrap().page {
                Page::Form if close => {}
                Page::Making(making) if !close => {
                    assert_eq!(making.started(), Some("new-agent"))
                }
                _ => panic!("a hire receipt may only complete its original Making page"),
            }
        });
    }
}

#[test]
fn here_edited_hire_retries_identically_until_its_local_folders_or_connection_change() {
    use crate::screen_tests::{click, rect_of, settle};
    use alfonso_core::wire::Op;

    for change_epoch in [false, true] {
        let (mut rt, calls) = tests::window(&["hire-start-failed"]);
        let old = "/work/hire-app/project";
        start_tests::list_reef(&mut rt, &[old]);
        rt.update(|s, _| s.data.sign_ins_transport_epoch = Some(1));
        tests::proposal(&mut rt, 0);
        settle(&mut rt, 3);
        let change = rect_of(&rt, proposal::CHANGE).expect("Change first");
        click(&mut rt, change);
        tests::until(&mut rt, "the Here draft can hire", |s| {
            opened(s, crate::state::FIRST)
                .and_then(|held| dispatch_control(s, held, false))
                .is_some()
        });
        let hire = rect_of(&rt, HIRE).expect("Hire");
        click(&mut rt, hire);
        tests::until(&mut rt, "the failed Here hire can retry", |s| {
            opened(s, crate::state::FIRST)
                .and_then(|held| dispatch_control(s, held, true))
                .is_some()
        });
        let retry = rect_of(&rt, RETRY).expect("Try again");
        click(&mut rt, retry);
        tests::until(&mut rt, "the identical retry has answered", |s| {
            opened(s, crate::state::FIRST)
                .and_then(|held| dispatch_control(s, held, true))
                .is_some()
        });
        assert_eq!(tests::sent(&calls, Op::CoreAgentHire).len(), 2);
        let retry = rect_of(&rt, RETRY).unwrap();
        if change_epoch {
            rt.update(|s, _| s.data.sign_ins_transport_epoch = Some(2));
        } else {
            start_tests::list_reef(&mut rt, &["/work/hire-app/replacement"]);
        }
        settle(&mut rt, 2);
        assert!(rect_of(&rt, RETRY).is_none());
        click(&mut rt, retry);
        let hires = tests::sent(&calls, Op::CoreAgentHire);
        assert_eq!(hires.len(), 2, "the obsolete Try again must not dispatch");
        assert_eq!(hires[0], hires[1]);
        assert!(tests::sent(&calls, Op::CoreAskAnswer).is_empty());
        assert!(tests::sent(&calls, Op::ProjectsEnumerate).is_empty());
    }
}
