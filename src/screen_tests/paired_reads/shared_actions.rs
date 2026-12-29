//! The checks every action on an Alfonso held on a paired computer shares,
//! through recording links: one for the paired computer and one for this
//! computer's registry. The controls follow the holder's offers and this
//! computer's approval facts; a press passes the input gate once; and the
//! last step before sending checks the review, the reads, the conflict key
//! and the reviewed session's offers again. What reaches each recorder is
//! what went past the split between the holder and this computer.

use std::sync::Mutex;

use alfonso_core::approval_registration::{ConnectedDevices, Permission};
use alfonso_core::gate::{Gate, Operation, Press};
use alfonso_core::panes::approval_key::{KeyState, Remote};
use alfonso_core::panes::details_dialog::elsewhere::Control;
use alfonso_core::panes::details_dialog::remote_actions::{
    Action, Approval, Conflict, ConflictKey, Done, Lapse, Outcome, Reads, Review, Unsent,
};
use alfonso_core::panes::details_dialog::shown_source::{ShownSource, Unavailable};
use alfonso_core::wire::Op::{self, *};
use alfonso_core::wire::agent_details::OpenWork;
use alfonso_core::wire::conn::{DETAILS_OFFERS, PairedError, PairedFailure};
use alfonso_core::wire::{call_options, projects};

use super::*;
use crate::dialog::details::{self, remote, remote::Subject};
use crate::source::agent_dialogs::Reply;
use crate::source::agent_dialogs::details::change::{Change, Destination, HereWrites, Pressed};
use crate::source::agent_dialogs::details::{self as source, Answer, Call};
use crate::source::approval_key::View;
use crate::state::{FIRST, WindowId};

const PROJECT: &str = "pj-paired";
const ROOT: &str = "/home/ada/Atlas";
const NOTES: &str = "/home/ada/Atlas-notes";
const CONTROL: &str = "details-paired-test";

mod approval_link;

fn ready() -> View {
    View {
        app: None,
        key: KeyState::Found {
            password_only: false,
        },
        remote: Remote::Registered { ours: true },
        devices: Some(ConnectedDevices::Registered),
        permission: Some(Permission::Eligible),
        permission_note: None,
        again_typed: None,
        vault: None,
        busy: None,
        setup_failure: None,
        turn_off_failure: None,
        typed: None,
        typed_expired: false,
    }
}

fn not_set_up() -> View {
    View {
        key: KeyState::Missing,
        remote: Remote::None,
        devices: Some(ConnectedDevices::NotRegistered),
        permission: Some(Permission::Off),
        ..ready()
    }
}

/// The window with its focused Alfonso, in project `PROJECT`, held on the
/// workshop, whose catalog shares `offers` when it has one; its details are
/// open, and the workshop's first offers have arrived.
fn on_workshop(offers: Option<&[Op]>, approval: Option<View>) -> (Paired, Arc<Recorder>) {
    on_workshop_with(offers, approval, |_| {}, |_, _| {})
}

/// The same, with the workshop's replies set by `prepare` before anything
/// is read, and `before_open` run once its details of the Alfonso have
/// come, before the dialog opens.
fn on_workshop_with(
    offers: Option<&[Op]>,
    approval: Option<View>,
    prepare: impl FnOnce(&Recorder),
    before_open: impl FnOnce(&mut Paired, &Recorder),
) -> (Paired, Arc<Recorder>) {
    let workshop = computer(&[&focus_agent()]);
    let configuration = json_of(include_str!(
        "../../../fixtures/agent-configuration-v1.5/samples.json"
    ))["fresh"]["reply"]
        .clone();
    workshop.reply("agent.configuration", bytes(&configuration));
    prepare(&workshop);
    if let Some(offers) = offers {
        workshop.offer(offers);
    }
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
            (WORKSHOP_BOX, "Workshop"),
        );
        in_project(s, agent);
        // The list of quick sessions looks at every paired computer. These
        // tests are of what the details ask one.
        s.data.quick_sessions.need_nothing();
        if let Some(view) = approval {
            s.data.approval_keys.scene(WORKSHOP, view);
        }
        s.data.agent_dialogs.held_details_replies = Some(Vec::new());
    });
    let agent = w.agent.clone();
    w.until("the workshop's details", |rt| {
        rt.state.data.details.by_agent.contains_key(&agent)
    });
    w.rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    before_open(&mut w, &workshop);
    open_in(&mut w, None);
    let which = window(&w, None);
    assert_eq!(review(&w, which).project.as_deref(), Some(PROJECT));
    if offers.is_some() {
        w.until("the workshop's offers", |rt| offered(rt, 1));
    }
    (w, workshop)
}

/// Gives the fleet's Alfonsos as the pinned identity read lists them, with
/// `agent` in the project `PROJECT`.
fn in_project(s: &mut App, agent: &str) {
    let fixture = json_of(include_str!(
        "../../../fixtures/agent-identity-reads-v1/fleet-identity.json"
    ));
    let agents: Vec<_> = s
        .model
        .agents
        .iter()
        .map(|held| {
            let mut reply = fixture[0]["reply"]["result"].clone();
            let mut entry = reply["agents"][2].clone();
            entry["agentId"] = json!(held.id);
            entry["displayName"] = json!(held.name);
            if held.id == agent {
                entry["project"] = json!({"id": PROJECT, "name": "Atlas"});
            }
            reply["agents"] = json!([entry]);
            let reply: AgentFleetIdentityReply = serde_json::from_value(reply).unwrap();
            let Presence::Present(mut agents) = reply.agents else {
                panic!("the pinned read lists agents")
            };
            agents.pop().unwrap()
        })
        .collect();
    s.data.fleet.replace(agents);
}

/// Opens the Alfonso's details in the window keyed `key`, the first for
/// none, and waits until they show.
fn open_in(w: &mut Paired, key: Option<&str>) {
    let agent = w.agent.clone();
    w.rt.set_window_key(key);
    w.rt.update(|s, tx| details::open(s, &agent, tx));
    w.rt.set_window_key(None);
    let which = window(w, key);
    w.until("the details", |rt| {
        remote::review(&rt.state, which).is_some()
    });
}

/// Shows the page `part` of the details in the window keyed `key`.
fn turn_to(
    w: &mut Paired,
    key: Option<&str>,
    part: alfonso_core::panes::details_dialog::window::Part,
) {
    w.rt.set_window_key(key);
    w.rt.update(|s, tx| details::show_page(s, part, tx));
    w.rt.set_window_key(None);
}

fn window(w: &Paired, key: Option<&str>) -> WindowId {
    w.rt.state.windows.id_of(key.or(FIRST))
}

/// Whether the workshop's catalog of `generation` is the one the window
/// holds for its current link.
fn offered(rt: &Runtime<App>, generation: u64) -> bool {
    let data = &rt.state.data;
    data.computer_bindings
        .get(WORKSHOP)
        .and_then(|link| data.details_actions.offers.catalog(WORKSHOP, link))
        .is_some_and(|catalog| catalog.generation() == Some(generation))
}

fn review(w: &Paired, which: WindowId) -> Review<WindowId> {
    remote::review(&w.rt.state, which).expect("the details are open")
}

fn control(w: &Paired, which: WindowId, action: Action, subject: &Subject<'_>) -> Option<Control> {
    remote::control_in(&w.rt.state, which, action, subject)
}

fn enabled(w: &Paired, action: Action, subject: &Subject<'_>) -> bool {
    let which = window(w, None);
    control(w, which, action, subject) == Some(Control::Button { enabled: true })
}

fn removable(root: &str) -> Subject<'_> {
    Subject {
        reads: Reads {
            removable_root: true,
            ..Reads::default()
        },
        root: Some(root),
        ..Subject::default()
    }
}

/// A press of `kind` on the control of `action` in `which`, drawn for the
/// dialog as it shows now.
fn press(
    w: &mut Paired,
    which: WindowId,
    action: Action,
    subject: &Subject<'_>,
    kind: Press,
) -> Option<Pressed> {
    let drawn = review(w, which);
    let operation = Operation {
        kind: "remove_root",
        target: format!("{action:?}"),
        choice: subject.root.unwrap_or_default().into(),
    };
    remote::press(
        &mut w.rt.state,
        which,
        CONTROL,
        &drawn,
        action,
        subject.origin,
        |s, opened| remote::control(s, opened, action, subject),
        operation,
        kind,
    )
}

fn holder_pair(pressed: &Pressed) -> alfonso_core::panes::details_dialog::remote_actions::Pair {
    match &pressed.review.source {
        ShownSource::Paired(holder) => holder.pair(),
        other => panic!("not a paired holder: {other:?}"),
    }
}

fn removal(pressed: Pressed, root: &str, attempt: &str) -> Change {
    let project = pressed.review.project.clone().expect("a project");
    let key = Action::Remove
        .conflict_key(
            &holder_pair(&pressed),
            &pressed.review.agent,
            Some((&project, root)),
        )
        .unwrap();
    Change {
        pressed,
        destination: Destination::Holder,
        op: ProjectRemoveRoot,
        params: projects::Write::remove_root(&project, root)
            .request()
            .params()
            .clone(),
        options: call_options(),
        key,
        attempt: attempt.into(),
        reads: |_, _| true,
    }
}

/// A retirement of the Alfonso through this computer's registry, after
/// the holder's preview.
fn retirement(pressed: Pressed, attempt: &str) -> Change {
    let key = Action::RetireHold
        .conflict_key(&holder_pair(&pressed), &pressed.review.agent, None)
        .unwrap();
    let agent = pressed.review.agent.clone();
    Change {
        pressed,
        destination: Destination::Here,
        op: AgentDispose,
        params: json!({"agent_id": agent, "request_key": attempt}),
        options: call_options(),
        key,
        attempt: attempt.into(),
        reads: |_, _| true,
    }
}

/// The recorded reply of case `index` in a set of recorded cases.
fn recorded_reply(set: &str, index: usize) -> Vec<u8> {
    bytes(&json_of(set)[index]["reply"])
}

const DISPOSED: usize = 13;
const WRITES: &str = include_str!("../../../fixtures/projects-place-v1/alfonso-writes.json");

/// What this computer's registry was asked, in order.
type Asked = Arc<Mutex<Vec<(Op, Value)>>>;

/// This computer's registry for the window's local changes, answering each
/// with `answer`: what it was asked, and the switch that holds a change
/// before its last checks while false.
fn here_registry(
    w: &mut Paired,
    answer: fn() -> Result<Vec<u8>, subc_client_rs::CallError>,
) -> (Asked, tokio::sync::watch::Sender<bool>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let recorded = asked.clone();
    let (open, gate) = tokio::sync::watch::channel(true);
    w.rt.update(move |s, _| {
        s.data.agent_dialogs.here_writes = Some(HereWrites {
            record: Arc::new(move |op, params| {
                recorded.lock().unwrap().push((op, params.clone()));
                answer()
            }),
            open: gate,
        });
    });
    (asked, open)
}

/// The registry's recorded answer to a retirement.
fn disposed() -> Result<Vec<u8>, subc_client_rs::CallError> {
    Ok(recorded_reply(WRITES, DISPOSED))
}

fn send(w: &mut Paired, change: Change) {
    let review = change.pressed.review.clone();
    source::send(
        &mut w.rt.state,
        review.window,
        &review.agent,
        Call::Change(Box::new(change)),
        review.opening.clone(),
        review.phase,
    );
}

/// Waits for `count` changes to end, and gives each one's attempt and
/// outcome.
fn outcomes(w: &mut Paired, count: usize) -> Vec<(String, Outcome<Done>)> {
    w.until("the changes' outcomes", |rt| {
        rt.state
            .data
            .agent_dialogs
            .held_details_replies
            .as_ref()
            .is_some_and(|held| held.len() >= count)
    });
    let held = w.rt.state.data.agent_dialogs.held_details_replies.as_mut();
    let agent = w.agent.clone();
    std::mem::take(held.unwrap())
        .into_iter()
        .map(|reply| match reply {
            Reply::Details(reply) => match reply.answer {
                Answer::Changed(changed) => {
                    // Each outcome names the Alfonso and action reviewed.
                    assert_eq!(changed.review.agent, agent);
                    assert!(matches!(
                        changed.action,
                        Action::Remove | Action::RetireHold | Action::Stop
                    ));
                    (changed.attempt, changed.outcome)
                }
                _ => panic!("not a change's outcome"),
            },
            _ => panic!("not a details reply"),
        })
        .collect()
}

fn writes(recorder: &Recorder, op: Op) -> usize {
    recorder
        .asked()
        .iter()
        .filter(|asked| asked.write && asked.method == op.name())
        .count()
}

#[test]
fn controls_follow_the_holders_offers_and_approval_and_the_rows_stay_as_they_are() {
    let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), Some(ready()));
    let rest = Subject::default();
    for action in [Action::OpenMove, Action::OpenArchive, Action::OpenRetire] {
        assert!(enabled(&w, action, &rest), "{action:?}");
    }
    assert!(enabled(&w, Action::Remove, &removable(ROOT)));
    // A confirmation needs its reads, which nothing gave here.
    assert!(!enabled(&w, Action::ConfirmMove, &rest));
    // Archive… and Retire… have adopted the controls: each draws its
    // button in place of the words that sent the person to the workshop.
    let button = |rt: &Runtime<App>, key: &str| {
        rt.elements()
            .iter()
            .any(|node| !node.exiting && node.key.as_deref() == Some(key))
    };
    let archive_button = |rt: &Runtime<App>| button(rt, "details-archive");
    assert!(archive_button(&w.rt));
    assert!(!drawn(&w.rt, "Archive it on Workshop"));
    assert!(button(&w.rt, "details-retire"));
    assert!(!drawn(&w.rt, "Retire it on Workshop"));

    // An open dialog follows each operation away and back.
    let without = |gone: Op| -> Vec<Op> {
        DETAILS_OFFERS
            .iter()
            .copied()
            .filter(|op| *op != gone)
            .collect()
    };
    workshop.offer(&without(AgentArchiveCancel));
    w.until("the archive cancel withdrawn", |rt| offered(rt, 2));
    let which = window(&w, None);
    assert_eq!(
        control(&w, which, Action::OpenArchive, &rest),
        Some(Control::There("Archive it on Workshop".into()))
    );
    w.until("the Archive row's words", |rt| {
        drawn(rt, "Archive it on Workshop")
    });
    assert!(enabled(&w, Action::OpenMove, &rest));
    workshop.offer(&without(AgentMove));
    w.until("the move withdrawn", |rt| offered(rt, 3));
    assert_eq!(
        control(&w, which, Action::OpenMove, &rest),
        Some(Control::Nothing)
    );
    assert!(enabled(&w, Action::OpenArchive, &rest));
    workshop.offer(&without(ProjectRemoveRoot));
    w.until("the removal withdrawn", |rt| offered(rt, 4));
    assert_eq!(
        control(&w, which, Action::Remove, &removable(ROOT)),
        Some(Control::There("Change these on Workshop".into()))
    );
    workshop.offer(DETAILS_OFFERS);
    w.until("every operation back", |rt| offered(rt, 5));
    for action in [Action::OpenMove, Action::OpenArchive] {
        assert!(enabled(&w, action, &rest), "{action:?} came back");
    }
    assert!(enabled(&w, Action::Remove, &removable(ROOT)));
    w.until("Archive… back", |rt| archive_button(rt));
    assert!(!drawn(&w.rt, "Archive it on Workshop"));
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 0);

    // Observed only while a dialog needs the workshop.
    assert!(
        w.rt.state
            .data
            .details_actions
            .offers
            .watched()
            .contains(WORKSHOP)
    );
    w.rt.update(|s, _| s.close_dialog(FIRST));
    w.until("the observation stopped", |rt| {
        rt.state.data.details_actions.offers.watched().is_empty()
    });
}

#[test]
fn unknown_offers_or_unread_approvals_disable_a_control_and_are_never_shown_as_missing() {
    // A link with no catalog says nothing of what it shares.
    let (w, workshop) = on_workshop(None, Some(ready()));
    let which = window(&w, None);
    let disabled = Some(Control::Button { enabled: false });
    for action in [Action::OpenMove, Action::OpenArchive, Action::OpenRetire] {
        assert_eq!(
            control(&w, which, action, &Subject::default()),
            disabled,
            "{action:?}"
        );
    }
    drop((w, workshop));

    // Nothing read yet of what this computer can approve for the workshop.
    let (mut w, _workshop) = on_workshop(Some(DETAILS_OFFERS), None);
    let link =
        w.rt.state
            .data
            .computer_bindings
            .get(WORKSHOP)
            .map(|link| link.number);
    assert_eq!(
        w.rt.state
            .data
            .approval_keys
            .details_readiness(WORKSHOP, link),
        Approval::Unknown
    );
    assert!(!enabled(&w, Action::OpenMove, &Subject::default()));
    assert!(!enabled(&w, Action::Remove, &removable(ROOT)));
    // Retire needs no approval key.
    assert!(enabled(&w, Action::OpenRetire, &Subject::default()));

    // Set up, then the key is lost: approvals are missing.
    w.rt.update(|s, _| s.data.approval_keys.scene(WORKSHOP, ready()));
    assert!(enabled(&w, Action::OpenMove, &Subject::default()));
    w.rt.update(|s, _| s.data.approval_keys.scene(WORKSHOP, not_set_up()));
    assert_eq!(
        w.rt.state
            .data
            .approval_keys
            .details_readiness(WORKSHOP, link),
        Approval::Missing
    );
    assert!(!enabled(&w, Action::OpenMove, &Subject::default()));
    assert!(enabled(&w, Action::OpenRetire, &Subject::default()));
}

#[test]
fn a_remote_holder_that_cannot_be_named_is_never_local() {
    let agent = focus_agent();
    // The workshop holds it, and its link hasn't answered.
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, None)],
            (WORKSHOP_BOX, "Workshop"),
        );
    });
    w.rt.update(|s, _| s.data.decide_for_test(&agent));
    assert_eq!(
        w.rt.state.data.shown_source(&agent),
        ShownSource::Unavailable(Unavailable::Waiting)
    );
    open_in(&mut w, None);
    let which = window(&w, None);
    assert_eq!(
        control(&w, which, Action::OpenRetire, &Subject::default()),
        Some(Control::Button { enabled: false })
    );

    // Its place names a box no paired computer carries: current reads come here, but
    // it is still not this computer's.
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, None)],
            (SHED_BOX, "Shed"),
        );
    });
    w.rt.update(|s, _| s.data.decide_for_test(&agent));
    assert!(!w.rt.state.data.elsewhere(&agent));
    assert_eq!(
        w.rt.state.data.shown_source(&agent),
        ShownSource::Unavailable(Unavailable::Unmatched)
    );
    open_in(&mut w, None);
    let which = window(&w, None);
    assert_eq!(
        control(&w, which, Action::OpenRetire, &Subject::default()),
        Some(Control::Button { enabled: false })
    );
    assert!(
        press(
            &mut w,
            which,
            Action::OpenRetire,
            &Subject::default(),
            Press::Direct
        )
        .is_none()
    );
}

#[test]
fn a_click_a_key_or_an_assistive_press_passes_the_gate_once_and_goes_to_the_holder() {
    let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), Some(ready()));
    let which = window(&w, None);
    let kinds = [
        ("click", Press::of_pointer(false, 1)),
        ("key", Press::of_key(false)),
        ("assistive", Press::Assistive),
    ];
    for (round, (path, kind)) in kinds.into_iter().enumerate() {
        let root = format!("{ROOT}-{path}");
        if kind == Press::Assistive {
            // The computer asks the person first; the press after that goes.
            crate::source::screen_reader::played::person_agrees(&mut w.rt);
            let first = press(&mut w, which, Action::Remove, &removable(&root), kind);
            assert!(first.is_none(), "sent before the person confirmed it");
            w.rt.frame(0.);
        }
        let pressed = press(&mut w, which, Action::Remove, &removable(&root), kind)
            .unwrap_or_else(|| panic!("the {path} press passes"));
        send(&mut w, removal(pressed, &root, path));
        w.until("the removal sent", |_| {
            writes(&workshop, ProjectRemoveRoot) == round + 1
        });
    }
    let sent: Vec<_> = workshop
        .asked()
        .into_iter()
        .filter(|asked| asked.write)
        .map(|asked| asked.params["root"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        sent,
        ["click", "key", "assistive"].map(|path| format!("{ROOT}-{path}"))
    );
    assert!(w.here.asked().iter().all(|asked| !asked.write));

    // Nothing passes for a second click of a double click, a held key's
    // repeat, a disabled control, or an operation the holder doesn't share.
    let refused = [Press::of_pointer(false, 2), Press::of_key(true)];
    for kind in refused {
        assert!(press(&mut w, which, Action::Remove, &removable(NOTES), kind).is_none());
    }
    assert!(
        press(
            &mut w,
            which,
            Action::ConfirmMove,
            &Subject::default(),
            Press::Direct
        )
        .is_none()
    );
    let mut fewer = DETAILS_OFFERS.to_vec();
    fewer.retain(|op| *op != ProjectRemoveRoot);
    workshop.offer(&fewer);
    w.until("the removal withdrawn", |rt| offered(rt, 2));
    assert!(
        press(
            &mut w,
            which,
            Action::Remove,
            &removable(NOTES),
            Press::Direct
        )
        .is_none()
    );
    w.idle();
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 3);
}

#[test]
fn an_offer_withdrawn_after_the_press_sends_nothing_until_a_fresh_review() {
    let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), Some(ready()));
    let (disposed, _open) = here_registry(&mut w, disposed);
    let which = window(&w, None);
    let without_details: Vec<Op> = DETAILS_OFFERS
        .iter()
        .copied()
        .filter(|op| *op != CoreAgentDetails)
        .collect();

    // The removal itself stays listed; a read it depends on goes.
    let pressed = press(
        &mut w,
        which,
        Action::Remove,
        &removable(ROOT),
        Press::Direct,
    )
    .unwrap();
    workshop.offer(&without_details);
    send(&mut w, removal(pressed.clone(), ROOT, "first"));
    assert_eq!(
        outcomes(&mut w, 1),
        [("first".into(), Outcome::Unsent(Unsent::NotShared))]
    );
    // Back again, the earlier review still sends nothing.
    workshop.offer(DETAILS_OFFERS);
    send(&mut w, removal(pressed, ROOT, "again"));
    assert_eq!(
        outcomes(&mut w, 1),
        [("again".into(), Outcome::Unsent(Unsent::NotShared))]
    );
    w.idle();
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 0);
    w.until("the offers back", |rt| offered(rt, 3));
    let fresh = press(
        &mut w,
        which,
        Action::Remove,
        &removable(ROOT),
        Press::Direct,
    )
    .unwrap();
    send(&mut w, removal(fresh, ROOT, "fresh"));
    assert!(matches!(
        &outcomes(&mut w, 1)[..],
        [(_, Outcome::Refused(_))]
    ));
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 1);

    // Retiring goes to this computer's registry, after the holder's preview
    // offer is checked again.
    let work = OpenWork {
        open_work: Vec::new(),
        total: 0,
    };
    let preview = Subject {
        reads: Reads {
            work: Some(&work),
            ..Reads::default()
        },
        ..Subject::default()
    };
    let without_work: Vec<Op> = DETAILS_OFFERS
        .iter()
        .copied()
        .filter(|op| *op != CoreAgentOpenWork)
        .collect();
    let held = press(&mut w, which, Action::RetireHold, &preview, Press::Direct).unwrap();
    workshop.offer(&without_work);
    send(&mut w, retirement(held.clone(), "retire-1"));
    assert_eq!(
        outcomes(&mut w, 1),
        [("retire-1".into(), Outcome::Unsent(Unsent::NotShared))]
    );
    workshop.offer(DETAILS_OFFERS);
    send(&mut w, retirement(held, "retire-1"));
    assert_eq!(
        outcomes(&mut w, 1),
        [("retire-1".into(), Outcome::Unsent(Unsent::NotShared))]
    );
    assert!(disposed.lock().unwrap().is_empty());
    w.until("the preview offer back", |rt| offered(rt, 5));
    let fresh = press(&mut w, which, Action::RetireHold, &preview, Press::Direct).unwrap();
    send(&mut w, retirement(fresh, "retire-2"));
    assert!(matches!(
        &outcomes(&mut w, 1)[..],
        [(_, Outcome::Done(Done::Disposed(_)))]
    ));
    assert_eq!(disposed.lock().unwrap().len(), 1);
    assert_eq!(disposed.lock().unwrap()[0].0, AgentDispose);
    // Exactly one local dispose, and none over the pairing.
    assert_eq!(writes(&workshop, AgentDispose), 0);
    assert_eq!(writes(&w.here, AgentDispose), 0);
}

#[test]
fn a_new_session_offering_the_same_operations_does_not_carry_a_review() {
    let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), Some(ready()));
    let which = window(&w, None);
    let pressed = press(
        &mut w,
        which,
        Action::Remove,
        &removable(ROOT),
        Press::Direct,
    )
    .unwrap();
    workshop.replace_session();
    // Both sessions start at generation one. Before the window takes the
    // new catalog it still sees that number, but the old offers have lapsed.
    assert!(offered(&w.rt, 1));
    assert!(!enabled(&w, Action::Remove, &removable(ROOT)));
    send(&mut w, removal(pressed, ROOT, "old"));
    assert!(matches!(
        &outcomes(&mut w, 1)[..],
        [(_, Outcome::Unsent(Unsent::Detached))]
    ));
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 0);
    w.until("Remove on the new session", |rt| {
        offered(rt, 1)
            && remote::control_in(&rt.state, which, Action::Remove, &removable(ROOT))
                == Some(Control::Button { enabled: true })
    });
    let fresh = press(
        &mut w,
        which,
        Action::Remove,
        &removable(ROOT),
        Press::Direct,
    )
    .unwrap();
    send(&mut w, removal(fresh, ROOT, "new"));
    outcomes(&mut w, 1);
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 1);
}

#[test]
fn a_review_lapses_when_the_alfonso_moves_away_and_back_or_its_project_changes() {
    let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), Some(ready()));
    let shed = computer(&[&w.agent]);
    let which = window(&w, None);
    let agent = w.agent.clone();
    let pressed = press(
        &mut w,
        which,
        Action::Remove,
        &removable(ROOT),
        Press::Direct,
    )
    .unwrap();
    let first = w.rt.state.data.binding_number(&agent);

    // A to B to A: the workshop holds it again, through a new binding.
    let both = [
        (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
        (SHED, SHED_BOX, Some(&shed)),
    ];
    w.hold_elsewhere(&agent, &both, (SHED_BOX, "Shed"));
    w.until("the move to the shed", |rt| {
        rt.state.data.binding_number(&agent) != first
    });
    let away = w.rt.state.data.binding_number(&agent);
    w.hold_elsewhere(&agent, &both, (WORKSHOP_BOX, "Workshop"));
    w.until("the move back", |rt| {
        rt.state.data.binding_number(&agent) != away
    });
    let lapsed = pressed
        .review
        .lapse(remote::review(&w.rt.state, which).as_ref());
    assert!(matches!(lapsed, Some(Lapse::Rebound | Lapse::Holder)));
    // A hold finished now would find the same, and an outcome landing now
    // is no longer this dialog's.
    assert!(!remote::still(&w.rt.state, &pressed.review));
    assert!(!remote::accepts(&w.rt.state, which, &pressed.review));
    send(&mut w, removal(pressed, ROOT, "before"));
    assert_eq!(
        outcomes(&mut w, 1),
        [("before".into(), Outcome::Unsent(Unsent::Lapsed))]
    );

    // A fresh review on the returned binding, then the project changes.
    w.until("the returned offers", |rt| {
        rt.state
            .data
            .computer_bindings
            .get(WORKSHOP)
            .is_some_and(|link| {
                rt.state
                    .data
                    .details_actions
                    .offers
                    .catalog(WORKSHOP, link)
                    .is_some_and(|catalog| catalog.generation().is_some())
            })
    });
    let pressed = press(
        &mut w,
        which,
        Action::Remove,
        &removable(ROOT),
        Press::Direct,
    )
    .unwrap();
    assert!(remote::still(&w.rt.state, &pressed.review));
    assert!(remote::accepts(&w.rt.state, which, &pressed.review));
    // A read the change depends on no longer holds for the binding.
    let stale = Change {
        reads: |_, _| false,
        ..removal(pressed.clone(), ROOT, "stale read")
    };
    send(&mut w, stale);
    assert_eq!(
        outcomes(&mut w, 1),
        [("stale read".into(), Outcome::Unsent(Unsent::Reads))]
    );
    w.rt.update(|s, _| {
        let held = s.model.agents.iter_mut().find(|held| held.id == agent);
        held.unwrap().project_id = Some("pj-other".into());
    });
    send(&mut w, removal(pressed, ROOT, "moved project"));
    assert_eq!(
        outcomes(&mut w, 1),
        [("moved project".into(), Outcome::Unsent(Unsent::Lapsed))]
    );
    w.idle();
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 0);
    assert_eq!(writes(&shed, ProjectRemoveRoot), 0);
}

#[test]
fn losing_the_holders_link_stops_an_unsent_change_and_disables_its_controls() {
    let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), Some(ready()));
    let which = window(&w, None);
    let agent = w.agent.clone();
    let pressed = press(
        &mut w,
        which,
        Action::Remove,
        &removable(ROOT),
        Press::Direct,
    )
    .unwrap();
    // The account no longer gives a link to the workshop.
    w.hold_elsewhere(
        &agent,
        &[(WORKSHOP, WORKSHOP_BOX, None)],
        (WORKSHOP_BOX, "Workshop"),
    );
    w.until("the workshop's link gone", |rt| {
        rt.state.data.computer_bindings.get(WORKSHOP).is_none()
    });
    assert_eq!(
        w.rt.state.data.shown_source(&agent),
        ShownSource::Unavailable(Unavailable::Waiting)
    );
    assert_eq!(
        control(&w, which, Action::Remove, &removable(ROOT)),
        Some(Control::Button { enabled: false })
    );
    send(&mut w, removal(pressed, ROOT, "after the link went"));
    assert_eq!(
        outcomes(&mut w, 1),
        [(
            "after the link went".into(),
            Outcome::Unsent(Unsent::Lapsed)
        )]
    );
    w.idle();
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 0);
}

#[test]
fn overlapping_removals_from_two_windows_send_once_and_independent_changes_proceed() {
    let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), Some(ready()));
    w.rt.update(|s, _| {
        s.open_test_window("b");
        let b = s.windows.id_of(Some("b"));
        *s.windows.get_mut(b).gate = Gate::settled(crate::gate::now(s));
    });
    open_in(&mut w, Some("b"));
    let (a, b) = (window(&w, None), window(&w, Some("b")));
    workshop.hold();

    let first = press(&mut w, a, Action::Remove, &removable(ROOT), Press::Direct).unwrap();
    let second = press(&mut w, b, Action::Remove, &removable(ROOT), Press::Direct).unwrap();
    send(&mut w, removal(first, ROOT, "from a"));
    w.until("A's removal sent", |_| {
        writes(&workshop, ProjectRemoveRoot) == 1
    });
    // Both windows see the root's key held.
    for which in [a, b] {
        assert_eq!(
            control(&w, which, Action::Remove, &removable(ROOT)),
            Some(Control::Button { enabled: false })
        );
    }
    send(&mut w, removal(second, ROOT, "from b"));
    assert_eq!(
        outcomes(&mut w, 1),
        [(
            "from b".into(),
            Outcome::Unsent(Unsent::Conflict(Conflict::OtherAttempt))
        )]
    );
    // Another root of the same project on the same pair goes ahead.
    let other = press(&mut w, b, Action::Remove, &removable(NOTES), Press::Direct).unwrap();
    send(&mut w, removal(other, NOTES, "notes"));
    w.until("the other root's removal sent", |_| {
        writes(&workshop, ProjectRemoveRoot) == 2
    });
    workshop.answer();
    assert_eq!(outcomes(&mut w, 2).len(), 2);
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 2);
    assert!(enabled(&w, Action::Remove, &removable(ROOT)));
}

#[test]
fn a_lost_answer_keeps_the_key_held_and_a_refusal_releases_it() {
    let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), Some(ready()));
    workshop.answer_when(
        ProjectRemoveRoot.name(),
        json!({"root": ROOT}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    workshop.answer_when(
        ProjectRemoveRoot.name(),
        json!({"root": NOTES}),
        Err(PairedError::Refused {
            code: "busy".into(),
            message: "busy".into(),
            detail: None,
        }),
    );
    let which = window(&w, None);
    let lost = press(
        &mut w,
        which,
        Action::Remove,
        &removable(ROOT),
        Press::Direct,
    )
    .unwrap();
    let key = removal(lost.clone(), ROOT, "lost").key;
    send(&mut w, removal(lost, ROOT, "lost"));
    assert_eq!(outcomes(&mut w, 1), [("lost".into(), Outcome::Uncertain)]);
    assert_eq!(
        w.rt.state
            .data
            .details_actions
            .in_flight
            .conflict(&key, None),
        Conflict::OtherAttempt
    );
    assert!(!enabled(&w, Action::Remove, &removable(ROOT)));
    // A new attempt waits for a read to settle the lost one; nothing goes.
    let again = removal(
        Pressed {
            review: review(&w, which),
            action: Action::Remove,
            catalog: lost_catalog(&w),
            presence: None,
        },
        ROOT,
        "again",
    );
    send(&mut w, again);
    assert_eq!(
        outcomes(&mut w, 1),
        [(
            "again".into(),
            Outcome::Unsent(Unsent::Conflict(Conflict::OtherAttempt))
        )]
    );
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 1);

    let refused = press(
        &mut w,
        which,
        Action::Remove,
        &removable(NOTES),
        Press::Direct,
    )
    .unwrap();
    let notes: ConflictKey = removal(refused.clone(), NOTES, "notes").key;
    send(&mut w, removal(refused, NOTES, "notes"));
    assert!(matches!(
        &outcomes(&mut w, 1)[..],
        [(_, Outcome::Refused(_))]
    ));
    assert_eq!(
        w.rt.state
            .data
            .details_actions
            .in_flight
            .conflict(&notes, None),
        Conflict::Clear
    );
}

/// The workshop's catalog as the window holds it now.
fn lost_catalog(w: &Paired) -> alfonso_core::wire::conn::DetailsCatalog {
    let data = &w.rt.state.data;
    let link = data.computer_bindings.get(WORKSHOP).unwrap();
    data.details_actions
        .offers
        .catalog(WORKSHOP, link)
        .unwrap()
        .clone()
}

mod archiving;
mod folders;
mod moving;
mod one_press;
mod retiring;
mod sending;
