//! An archive of an Alfonso held on a paired computer, through recording
//! links for the workshop that holds it, the shed and this computer. The
//! form reads the workshop's open work and its protection, never this
//! computer's archives; only account backup keys let the start go, once,
//! through the input gate, as a paired change to the workshop. The archive
//! is then followed, and cancelled, on the workshop whoever holds the
//! Alfonso next, and its file stays there. A lost answer is never sent
//! again by itself: a start's request key stays with the pairing it went
//! to, and a Cancel's with its archive, for an explicit press.
//!
//! The replies come from the recorded paired archive set
//! (`fixtures/paired-app-actions-v1/archive.json`), with the recording's
//! Alfonso replaced by the window's. Statuses before the recorded final one
//! are made up for the tests and labelled synthetic.

use alfonso_core::panes::archive as words;
use alfonso_core::panes::details_dialog::UNANSWERED;
use alfonso_core::panes::details_dialog::shown_source::ComputerLink;
use alfonso_core::wire::archive::{Stage, Started, Status, Ticket, archive_params, cancel_params};
use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::source::archive::{Accepted, Origin, State, changed, start_paired};

/// The recorded archive's id.
const CUT: &str = "11111111111111111111111111111111";
/// The Alfonso the recording names.
const RECORDED_AGENT: &str = "agent_0000000000000042";
const ARCHIVE: &str = "details-archive";
const START: &str = "details-archive-start";
const CANCEL: &str = "details-archive-cancel";
const REREAD: &str = "details-archive-reread";
const STOP: &str = "details-archive-stop";
const SAVE: &str = "details-archive-copy";

fn recorded() -> Vec<Value> {
    json_of(include_str!(
        "../../../../fixtures/paired-app-actions-v1/archive.json"
    ))
    .as_array()
    .unwrap()
    .clone()
}

/// `reply` as it would name `agent` rather than the recording's Alfonso.
fn naming(reply: &Value, agent: &str) -> Vec<u8> {
    serde_json::to_string(reply)
        .unwrap()
        .replace(RECORDED_AGENT, agent)
        .into_bytes()
}

/// The recorded `agent.archive_targets` reply that says `protection`, or
/// none.
fn targets(agent: &str, protection: Option<&str>) -> Vec<u8> {
    let row = recorded()
        .into_iter()
        .find(|row| {
            row["op"] == "agent.archive_targets"
                && row["reply"]["result"]
                    .get("protection")
                    .and_then(Value::as_str)
                    == protection
        })
        .unwrap();
    naming(&row["reply"], agent)
}

/// The recorded reply to `op` whose request key or refusal code is `which`.
fn recorded_reply(op: &str, which: &str, agent: &str) -> Vec<u8> {
    let row = recorded()
        .into_iter()
        .find(|row| {
            row["op"] == op
                && (row["request"]["request_key"] == which || row["reply"]["code"] == which)
        })
        .unwrap();
    naming(&row["reply"], agent)
}

/// The recorded refusal `code` as the paired link reports it.
fn refusal(op: &str, code: &str) -> Result<Vec<u8>, PairedError> {
    let reply: Value = serde_json::from_slice(&recorded_reply(op, code, RECORDED_AGENT)).unwrap();
    Err(PairedError::Refused {
        code: code.into(),
        message: reply["message"].as_str().unwrap().into(),
        detail: reply.get("detail").cloned(),
    })
}

/// A status of the recorded archive of `agent` at `state`.
fn status(agent: &str, state: Value) -> Value {
    json!({"agent_id": agent, "cut_id": CUT, "state": state})
}

/// `status` as a status read answers it.
fn read_of(status: Value) -> Vec<u8> {
    bytes(&json!({ "result": status }))
}

/// The recorded final status of the archive of `agent`, as its watch
/// carried it.
fn done(agent: &str) -> Vec<u8> {
    let row = recorded()
        .into_iter()
        .find(|row| row["op"] == "agent.archive_watch")
        .unwrap();
    naming(&row["frames"][0], agent)
}

/// Synthetic: a status before the recorded final one.
fn freezing(agent: &str) -> Value {
    status(agent, json!({"kind": "freezing"}))
}

/// A computer that shares every details operation and archives `agent`
/// with account backup keys: its status reads say the archive is freezing
/// (synthetic), and its watch stays open with nothing more.
fn archiver(agent: &str) -> Arc<Recorder> {
    let recorder = computer(&[agent]);
    let work = json_of(include_str!(
        "../../../../fixtures/agent-open-work-v1/empty.json"
    ));
    recorder
        .reply(
            "agent.archive_targets",
            targets(agent, Some("account_keys")),
        )
        .reply("agent.open_work", bytes(&work["reply"]))
        .reply(
            "agent.archive",
            recorded_reply("agent.archive", "older-engram", agent),
        )
        .reply("agent.archive_status", read_of(freezing(agent)))
        // Synthetic, in the shape of the recorded Cancel answer in
        // fixtures/agent-archive-v1/admission.json.
        .reply(
            "agent.archive_cancel",
            bytes(&json!({"result": {"cut_id": CUT, "state": {"kind": "cancelling"}}})),
        )
        .events("agent.archive_watch", Vec::new());
    recorder.offer(DETAILS_OFFERS);
    recorder
}

/// The window with its focused Alfonso held on `workshop`, the shed paired
/// too, approvals ready for both, and the details open once the workshop's
/// offers have arrived.
fn held_on(workshop: &Arc<Recorder>, shed: &Arc<Recorder>) -> Paired {
    let configuration = json_of(include_str!(
        "../../../../fixtures/agent-configuration-v1.5/samples.json"
    ))["fresh"]["reply"]
        .clone();
    workshop.reply("agent.configuration", bytes(&configuration));
    let computers = [
        (WORKSHOP, WORKSHOP_BOX, Some(workshop)),
        (SHED, SHED_BOX, Some(shed)),
    ];
    let mut w = window_with(|s, agent| {
        place_elsewhere(s, agent, &computers, (WORKSHOP_BOX, "Workshop"));
        in_project(s, agent);
        s.data.approval_keys.scene(WORKSHOP, ready());
        s.data.approval_keys.scene(SHED, ready());
    });
    w.rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    open_in(&mut w, None);
    w.until("the workshop's offers", |rt| offered(rt, 1));
    w.idle();
    w
}

fn shows(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|node| !node.exiting && node.key.as_deref() == Some(key))
}

/// How many times `words` are drawn.
fn times_drawn(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|node| {
            !node.exiting
                && node
                    .text
                    .as_deref()
                    .is_some_and(|text| text.contains(words))
        })
        .count()
}

/// Focuses the control keyed `key` and presses Return on it, as the
/// keyboard does: a control that can't act takes no focus and no press.
fn press_on(w: &mut Paired, key: &str) {
    press_unsettled(w, key);
    crate::screen_tests::settle(&mut w.rt, 2);
}

/// The same, without drawing after the press.
fn press_unsettled(w: &mut Paired, key: &str) {
    let key = key.to_owned();
    w.rt.update(move |_, tx| tx.focus(key, true));
    crate::screen_tests::settle(&mut w.rt, 2);
    w.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
}

/// What `recorder` was asked of `method` other than a watch: each one's
/// parameters, and whether it was a change.
fn asked(recorder: &Recorder, method: &str) -> Vec<(Value, bool)> {
    recorder
        .asked()
        .into_iter()
        .filter(|asked| asked.method == method && !asked.watch)
        .map(|asked| (asked.params, asked.write))
        .collect()
}

fn count(recorder: &Recorder, method: &str) -> usize {
    asked(recorder, method).len()
}

/// Every archive operation `recorder` was asked, watches included.
fn archive_asked(recorder: &Recorder) -> Vec<String> {
    recorder
        .asked()
        .into_iter()
        .map(|asked| asked.method)
        .filter(|method| method.starts_with("agent.archive") || method.starts_with("archive."))
        .collect()
}

/// Opens Archive… and waits until the confirmation says what the holder
/// said about protection.
fn open_archive(w: &mut Paired, notice: &str) {
    assert!(shows(&w.rt, ARCHIVE), "Archive\u{2026} is drawn");
    press_on(w, ARCHIVE);
    let notice = notice.to_owned();
    w.until("the holder's protection", move |rt| drawn(rt, &notice));
}

/// The account-keys confirmation for the workshop.
fn on_workshop_with_keys() -> String {
    words::remote_account_keys("Workshop")
}

/// The start `recorder` was asked, checked as the one change for `agent`
/// with account keys: its request key.
fn started(recorder: &Recorder, agent: &str, starts: usize) -> String {
    let asked = asked(recorder, "agent.archive");
    assert_eq!(asked.len(), starts, "starts reaching that computer");
    let (params, write) = asked.last().unwrap();
    assert!(write, "a start is a change");
    let key = params["request_key"].as_str().expect("a request key");
    assert_eq!(
        params,
        &archive_params(agent, key, None),
        "no password or ticket crosses computers"
    );
    key.to_owned()
}

/// Presses the confirmation's start and waits until `recorder` was asked
/// it `starts` times in all: one press, one change, named for `computer`.
fn press_start(w: &mut Paired, recorder: &Arc<Recorder>, computer: &str, starts: usize) -> String {
    crate::gate::take_authorized();
    press_on(w, START);
    let held = Arc::clone(recorder);
    w.until("the start", move |_| {
        count(&held, "agent.archive") == starts
    });
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press, one change");
    assert_eq!(authorized[0].kind, "agent.archive");
    assert!(
        authorized[0].target.contains(computer),
        "the press names the computer it goes to: {}",
        authorized[0].target
    );
    started(recorder, &w.agent.clone(), starts)
}

/// The workshop's conflict key for archives of `agent`, as a control that
/// follows `own` sees it.
fn workshop_key(w: &Paired, own: Option<&str>) -> Conflict {
    let key = Action::ConfirmArchive
        .conflict_key(
            &alfonso_core::panes::details_dialog::remote_actions::Pair {
                member: WORKSHOP_BOX.into(),
                fingerprint: WORKSHOP.into(),
                pairing_id: None,
            },
            &w.agent,
            None,
        )
        .unwrap();
    w.rt.state
        .data
        .details_actions
        .in_flight
        .conflict(&key, own)
}

/// The archive of the window's Alfonso as kept now.
fn entry_state(w: &Paired) -> Option<&State> {
    w.rt.state
        .data
        .archives
        .get(&w.agent)
        .map(|entry| &entry.state)
}

#[test]
fn reopening_archive_follows_and_cancels_only_on_the_original_holder() {
    let agent = focus_agent();
    let workshop = archiver(&agent);
    let shed = archiver(&agent);
    let mut reply: Value = serde_json::from_slice(&targets(&agent, Some("account_keys"))).unwrap();
    reply["result"]["open_archive"] = json!({"cut_id":CUT});
    workshop.replace_reply_when("agent.archive_targets", json!({}), &bytes(&reply));
    let mut w = held_on(&workshop, &shed);
    press_on(&mut w, ARCHIVE);
    w.until("the holder confirmed the running archive", |rt| {
        shows(rt, CANCEL)
    });
    assert!(!shows(&w.rt, START));
    assert_eq!(count(&workshop, "agent.archive"), 0);
    assert_eq!(count(&workshop, "agent.archive_cancel"), 0);
    assert_eq!(
        asked(&workshop, "agent.archive_status")[0].0,
        json!({"cut_id":CUT})
    );
    press_on(&mut w, CANCEL);
    let held = workshop.clone();
    w.until("the original holder received Cancel", move |_| {
        count(&held, "agent.archive_cancel") == 1
    });
    cancelled(&workshop, 1);
    assert_eq!(count(&shed, "agent.archive_status"), 0);
    assert_eq!(count(&shed, "agent.archive_cancel"), 0);
}

#[test]
fn an_archive_reads_the_holder_starts_there_once_and_is_saved_there() {
    let agent = focus_agent();
    let workshop = archiver(&agent);
    let frames = workshop.live_events("agent.archive_watch");
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    open_archive(&mut w, &on_workshop_with_keys());
    // The confirmation as drawn: the holder's account keys, a start for the
    // Alfonso, no password fields.
    let name = w.rt.state.agent(&agent).unwrap().name.clone();
    assert!(drawn(&w.rt, &words::archive_button(&name)));
    assert!(!shows(&w.rt, "details-archive-password"));
    assert_eq!(count(&workshop, "agent.archive_targets"), 1);
    assert_eq!(count(&workshop, "agent.open_work"), 1);
    assert_eq!(
        count(&workshop, "agent.archive"),
        0,
        "opening sends nothing"
    );

    let key = press_start(&mut w, &workshop, WORKSHOP, 1);
    // Followed at the workshop: one status read, then its watch.
    let held = Arc::clone(&workshop);
    w.until("the archive followed on the workshop", move |_| {
        count(&held, "agent.archive_status") >= 1 && held.watching_method("agent.archive_watch")
    });
    for (params, write) in asked(&workshop, "agent.archive_status") {
        assert!(!write, "a status read is a read");
        assert_eq!(params, json!({"cut_id": CUT}));
    }
    w.until("its progress", |rt| drawn(rt, &format!("Archiving {name}")));
    frames.send(done(&agent)).unwrap();
    w.until("the archive saved on the workshop", |rt| {
        drawn(rt, &words::saved_on("Workshop"))
    });
    assert!(drawn(&w.rt, words::NOT_IN_BACKUP));
    assert!(
        !drawn(&w.rt, &words::file_location("Workshop")),
        "where the file is is said once"
    );
    assert!(!shows(&w.rt, SAVE), "no copy is offered here");
    assert!(!drawn(&w.rt, words::SAVE_COPY));
    assert!(!drawn(&w.rt, words::BRING_BACK));
    let Some(State::Accepted(held)) = entry_state(&w) else {
        panic!("the archive is kept");
    };
    assert_eq!(
        held.file,
        alfonso_core::panes::details_dialog::Reading::Queued,
        "its file is never looked for here"
    );
    w.idle();
    assert_eq!(started(&workshop, &agent, 1), key, "never sent again");
    assert!(archive_asked(&shed).is_empty(), "nothing asked of the shed");
    assert!(
        archive_asked(&w.here).is_empty(),
        "nothing of this computer's archives is read: {:?}",
        archive_asked(&w.here)
    );
}

#[test]
fn only_account_keys_let_an_archive_start_and_check_again_only_reads() {
    let agent = focus_agent();
    let password = words::remote_password("Workshop", &agent_name(&agent));
    let unknown = words::remote_protection_unknown("Workshop");
    for (reply, notice, check_again) in [
        (targets(&agent, Some("password_required")), &password, false),
        (targets(&agent, None), &unknown, true),
        (synthetic_protection(&agent, Value::Null), &unknown, true),
        (
            synthetic_protection(&agent, json!("future_protection")),
            &unknown,
            true,
        ),
    ] {
        let workshop = archiver(&agent);
        workshop.replace_reply_when("agent.archive_targets", json!({}), &reply);
        let shed = archiver(&agent);
        let mut w = held_on(&workshop, &shed);
        open_archive(&mut w, notice);
        w.idle();
        assert_eq!(shows(&w.rt, REREAD), check_again, "{notice}");
        crate::gate::take_authorized();
        press_on(&mut w, START);
        w.idle();
        assert!(crate::gate::take_authorized().is_empty(), "no press passes");
        if check_again {
            press_on(&mut w, REREAD);
            let held = Arc::clone(&workshop);
            w.until("the holder read again", move |_| {
                count(&held, "agent.archive_targets") == 2
            });
            w.idle();
        }
        assert_eq!(count(&workshop, "agent.archive"), 0, "{notice}");
        assert!(archive_asked(&w.here).is_empty());
        assert!(archive_asked(&shed).is_empty());
    }
}

/// The name the fleet gives `agent`.
fn agent_name(agent: &str) -> String {
    crate::screen_tests::window_of((1400., 1000.))
        .state
        .agent(agent)
        .unwrap()
        .name
        .clone()
}

/// Synthetic: the recorded account-keys reply with `protection` in place
/// of what it says.
fn synthetic_protection(agent: &str, protection: Value) -> Vec<u8> {
    let mut reply: Value = serde_json::from_slice(&targets(agent, Some("account_keys"))).unwrap();
    reply["result"]["protection"] = protection;
    bytes(&reply)
}

#[test]
fn the_holders_refusals_are_said_and_a_start_is_never_sent_again() {
    let agent = focus_agent();
    let name = agent_name(&agent);
    let password = words::remote_password("Workshop", &name);
    let unknown = words::remote_protection_unknown("Workshop");
    let elsewhere = format!("{name} lives on Computer A. Archive it from there.");
    for (code, said, check_again) in [
        ("protection_not_remote", &password, false),
        ("archive_protection_unavailable", &password, false),
        ("unavailable", &unknown, true),
        ("held_elsewhere", &elsewhere, false),
    ] {
        let workshop = archiver(&agent);
        workshop.replace_answer("agent.archive", json!({}), refusal("agent.archive", code));
        let shed = archiver(&agent);
        let mut w = held_on(&workshop, &shed);
        open_archive(&mut w, &on_workshop_with_keys());
        press_start(&mut w, &workshop, WORKSHOP, 1);
        let said_now = said.clone();
        w.until("the refusal", move |rt| drawn(rt, &said_now));
        w.idle();
        assert_eq!(times_drawn(&w.rt, said), 1, "{code} is said once");
        assert_eq!(shows(&w.rt, REREAD), check_again, "{code}");
        assert_eq!(
            workshop_key(&w, None),
            Conflict::Clear,
            "a refusal releases the key"
        );
        crate::gate::take_authorized();
        // A refusal about protection leaves the start disabled; any other
        // leaves it to a fresh press, which these cases don't make.
        if code != "held_elsewhere" {
            press_on(&mut w, START);
        }
        if check_again {
            // Check again reads the holder again and sends nothing else.
            press_on(&mut w, REREAD);
            let held = Arc::clone(&workshop);
            w.until("the holder read again", move |_| {
                count(&held, "agent.archive_targets") == 2
            });
        }
        w.idle();
        assert_eq!(
            count(&workshop, "agent.archive"),
            1,
            "{code}: never sent again"
        );
        assert!(crate::gate::take_authorized().is_empty(), "{code}");
        assert!(archive_asked(&shed).is_empty());
        assert!(archive_asked(&w.here).is_empty());
    }
}

#[test]
fn waiting_for_its_turn_says_so_and_never_stops_the_turn() {
    let agent = focus_agent();
    let workshop = archiver(&agent);
    // The stage as fixtures/agent-archive-v1/admission.json records it.
    let waiting = status(
        &agent,
        json!({"kind": "waiting_for_turn", "harness": "host", "module": "runner",
               "run_id": "run-one", "session": "session-1"}),
    );
    workshop.replace_reply_when("agent.archive_status", json!({}), &read_of(waiting));
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    open_archive(&mut w, &on_workshop_with_keys());
    press_start(&mut w, &workshop, WORKSHOP, 1);
    w.until("the turn it waits for", |rt| {
        drawn(rt, "Finishing its current turn")
    });
    w.idle();
    assert!(
        !shows(&w.rt, STOP),
        "no turn on another computer is stopped here"
    );
    let which = window(&w, None);
    assert!(crate::dialog::details::archive::stop_target(&w.rt.state, which).is_none());
    for recorder in [&workshop, &shed, &w.here] {
        assert_eq!(count(recorder, "session.stop"), 0);
    }
}

/// Whether the archive of `agent` is followed over its computer's current
/// link, as Cancel needs.
fn followed_over_current_link(rt: &Runtime<App>, agent: &str) -> bool {
    let data = &rt.state.data;
    data.archives
        .get(agent)
        .and_then(|entry| entry.origin.as_ref())
        .is_some_and(|origin| {
            data.computer_bindings
                .get(&origin.link.pair.fingerprint)
                .is_some_and(|link| link.number == origin.link.generation)
        })
}

/// Starts an archive on `workshop` and waits until it is followed there,
/// with Cancel drawn.
fn archiving(w: &mut Paired, workshop: &Arc<Recorder>) {
    open_archive(w, &on_workshop_with_keys());
    press_start(w, workshop, WORKSHOP, 1);
    let agent = w.agent.clone();
    w.until("Cancel under the archive", move |rt| {
        shows(rt, CANCEL) && followed_over_current_link(rt, &agent)
    });
    w.idle();
}

/// Gives the window the link `workshop` under the fingerprint
/// `fingerprint`, which replaces the workshop's earlier one, and the
/// shed's.
fn link_computers(w: &mut Paired, workshop: (&str, &Arc<Recorder>), shed: &Arc<Recorder>) {
    let (fingerprint, workshop) = (workshop.0.to_owned(), Arc::clone(workshop.1));
    let shed = Arc::clone(shed);
    w.rt.update(move |s, _| {
        s.data.links.stand_in(
            &[(fingerprint.as_str(), WORKSHOP_BOX), (SHED, SHED_BOX)],
            [
                (fingerprint.clone(), Some(workshop.link())),
                (SHED.to_owned(), Some(shed.link())),
            ],
        );
    });
}

fn generation(w: &Paired, computer: &str) -> Option<u64> {
    w.rt.state
        .data
        .computer_bindings
        .get(computer)
        .map(|link| link.number)
}

/// The Cancel `recorder` was asked last, checked as a change of the
/// recorded archive: its request key.
fn cancelled(recorder: &Recorder, cancels: usize) -> String {
    let asked = asked(recorder, "agent.archive_cancel");
    assert_eq!(asked.len(), cancels, "Cancels reaching that computer");
    let (params, write) = asked.last().unwrap();
    assert!(write, "a Cancel is a change");
    let key = params["request_key"].as_str().expect("a request key");
    assert_eq!(params, &cancel_params(CUT, key));
    key.to_owned()
}

#[test]
fn cancel_goes_to_the_computer_the_archive_started_on_whoever_holds_it_now() {
    let agent = focus_agent();
    let name = agent_name(&agent);
    let workshop = archiver(&agent);
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    archiving(&mut w, &workshop);
    // The shed holds the Alfonso now.
    let computers = [
        (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
        (SHED, SHED_BOX, Some(&shed)),
    ];
    w.hold_elsewhere(&agent, &computers, (SHED_BOX, "Shed"));
    let shown = agent.clone();
    w.until("the shed holding it", move |rt| {
        matches!(rt.state.data.shown_source(&shown),
            ShownSource::Paired(holder) if holder.fingerprint == SHED)
    });
    let followed = agent.clone();
    w.until("Cancel still there", move |rt| {
        shows(rt, CANCEL) && followed_over_current_link(rt, &followed)
    });
    crate::gate::take_authorized();
    press_on(&mut w, CANCEL);
    let held = Arc::clone(&workshop);
    w.until("the Cancel on the workshop", move |_| {
        count(&held, "agent.archive_cancel") == 1
    });
    cancelled(&workshop, 1);
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press, one change");
    assert_eq!(authorized[0].kind, "agent.archive_cancel");
    assert!(authorized[0].target.contains(WORKSHOP));
    let cancelling = format!("Cancelling: putting {name} back as it was");
    w.until("the archive cancelling", move |rt| drawn(rt, &cancelling));
    assert!(!shows(&w.rt, CANCEL), "nothing left to cancel");
    w.idle();
    assert!(archive_asked(&shed).is_empty(), "nothing asked of the shed");
    assert!(archive_asked(&w.here).is_empty(), "nothing asked here");
    assert_eq!(count(&workshop, "agent.archive"), 1);
    assert_eq!(count(&workshop, "agent.archive_cancel"), 1);
}

#[test]
fn a_lost_cancel_goes_again_only_on_a_press_under_its_own_key_and_its_answer_releases_it() {
    let agent = focus_agent();
    let workshop = archiver(&agent);
    workshop.replace_answer(
        "agent.archive_cancel",
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    archiving(&mut w, &workshop);
    let reads = count(&workshop, "agent.archive_status");
    press_on(&mut w, CANCEL);
    w.until("the lost answer", |rt| drawn(rt, UNANSWERED));
    let key = cancelled(&workshop, 1);
    // Its status is read at the workshop; the Cancel isn't sent again.
    let held = Arc::clone(&workshop);
    w.until("the status read after the lost Cancel", move |_| {
        count(&held, "agent.archive_status") > reads
    });
    w.idle();
    assert_eq!(count(&workshop, "agent.archive_cancel"), 1);
    // That status says the archive is still freezing: it proves nothing of
    // the Cancel, which keeps its key.
    assert_eq!(workshop_key(&w, None), Conflict::OtherAttempt, "held");
    assert_eq!(
        workshop_key(&w, Some(&key)),
        Conflict::SameUnansweredRequest
    );

    // Pressed again, it is the same Cancel: same key, same archive.
    workshop.replace_reply_when(
        "agent.archive_cancel",
        json!({}),
        &bytes(&json!({"result": {"cut_id": CUT, "state": {"kind": "cancelling"}}})),
    );
    w.until("Cancel again", |rt| shows(rt, CANCEL));
    press_on(&mut w, CANCEL);
    let held = Arc::clone(&workshop);
    w.until("the second sending", move |_| {
        count(&held, "agent.archive_cancel") == 2
    });
    assert_eq!(cancelled(&workshop, 2), key);
    let agent_now = agent.clone();
    w.until("the key released", move |rt| {
        let key = Action::Cancel
            .conflict_key(
                &alfonso_core::panes::details_dialog::remote_actions::Pair {
                    member: WORKSHOP_BOX.into(),
                    fingerprint: WORKSHOP.into(),
                    pairing_id: None,
                },
                &agent_now,
                None,
            )
            .unwrap();
        rt.state.data.details_actions.in_flight.conflict(&key, None) == Conflict::Clear
    });
    w.idle();
    assert_eq!(count(&workshop, "agent.archive_cancel"), 2);
    assert!(archive_asked(&shed).is_empty());
}

#[test]
fn a_declined_or_late_cancel_is_said_and_never_sent_again() {
    let agent = focus_agent();
    let name = agent_name(&agent);
    for (code, said) in [
        (
            "operator_declined",
            "You declined, so nothing was changed.".to_owned(),
        ),
        (
            "cancel_too_late",
            format!("It\u{2019}s too late to cancel: {name} is already being moved."),
        ),
    ] {
        let workshop = archiver(&agent);
        workshop.replace_answer(
            "agent.archive_cancel",
            json!({}),
            refusal("agent.archive_cancel", code),
        );
        let shed = archiver(&agent);
        let mut w = held_on(&workshop, &shed);
        archiving(&mut w, &workshop);
        press_on(&mut w, CANCEL);
        let words_now = said.clone();
        w.until("the refusal", move |rt| drawn(rt, &words_now));
        w.idle();
        assert_eq!(
            workshop_key(&w, None),
            Conflict::Clear,
            "{code} releases the key"
        );
        // Too late: nothing is left to cancel.
        assert_eq!(shows(&w.rt, CANCEL), code == "operator_declined", "{code}");
        assert_eq!(count(&workshop, "agent.archive_cancel"), 1, "{code}");
        assert_eq!(count(&workshop, "agent.archive"), 1);
        assert!(archive_asked(&shed).is_empty());
    }
}

#[test]
fn a_status_answering_after_the_final_frame_keeps_the_ending_in_either_order() {
    let agent = focus_agent();
    let name = agent_name(&agent);

    // The status read after a lost Cancel answers first, then the final
    // frame comes.
    let workshop = archiver(&agent);
    let frames = workshop.live_events("agent.archive_watch");
    workshop.replace_answer(
        "agent.archive_cancel",
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    archiving(&mut w, &workshop);
    // Synthetic: the archive cancelling.
    workshop.replace_reply_when(
        "agent.archive_status",
        json!({}),
        &read_of(status(&agent, json!({"kind": "cancelling"}))),
    );
    press_on(&mut w, CANCEL);
    let cancelling = format!("Cancelling: putting {name} back as it was");
    w.until("the status read's answer", move |rt| drawn(rt, &cancelling));
    frames.send(done(&agent)).unwrap();
    w.until("the ending", |rt| drawn(rt, &words::saved_on("Workshop")));
    w.idle();
    assert!(!shows(&w.rt, CANCEL));
    assert_eq!(
        workshop_key(&w, None),
        Conflict::Clear,
        "the status read showing it cancelling settles the lost Cancel"
    );
    assert_eq!(count(&workshop, "agent.archive"), 1);
    assert_eq!(count(&workshop, "agent.archive_cancel"), 1);

    // The final frame comes while the status read is on its way, and the
    // read answers after it with an earlier stage.
    let workshop = archiver(&agent);
    let frames = workshop.live_events("agent.archive_watch");
    workshop.replace_answer(
        "agent.archive_cancel",
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    archiving(&mut w, &workshop);
    let reads = count(&workshop, "agent.archive_status");
    // The Cancel waits before its last checks while the window draws, then
    // goes and is answered with no frame drawn, so the status read it
    // leads to is the first thing held.
    workshop.hold_changes();
    press_on(&mut w, CANCEL);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while workshop.changes_waiting() < 1 {
        assert!(
            std::time::Instant::now() < deadline,
            "never saw the Cancel wait"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    workshop.release_changes();
    while workshop.answered("agent.archive_cancel") < 1 {
        assert!(
            std::time::Instant::now() < deadline,
            "never saw the Cancel answered"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    workshop.hold();
    let held = Arc::clone(&workshop);
    w.until("the status read on its way", move |_| {
        count(&held, "agent.archive_status") > reads
    });
    frames.send(done(&agent)).unwrap();
    w.until("the ending", |rt| drawn(rt, &words::saved_on("Workshop")));
    workshop.answer();
    let held = Arc::clone(&workshop);
    w.until("the late status read answered", move |_| {
        held.answered("agent.archive_status") > reads
    });
    w.idle();
    assert!(
        drawn(&w.rt, &words::saved_on("Workshop")),
        "the ending stays"
    );
    match entry_state(&w) {
        Some(State::Accepted(held)) => assert_eq!(
            held.progress.phase(),
            alfonso_core::panes::archive::Phase::Done,
            "an earlier stage read late never replaces the ending"
        ),
        _ => panic!("the archive is kept"),
    }
    assert!(!shows(&w.rt, CANCEL), "Cancel stays off");
    assert_eq!(
        workshop_key(&w, None),
        Conflict::Clear,
        "the final frame after the lost answer settles the Cancel"
    );
    assert_eq!(count(&workshop, "agent.archive"), 1);
    assert_eq!(count(&workshop, "agent.archive_cancel"), 1);
    assert!(archive_asked(&shed).is_empty());
}

/// Waits, drawing nothing, until `ready` holds.
fn without_frames(what: &str, ready: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !ready() {
        assert!(std::time::Instant::now() < deadline, "never saw {what}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn a_final_frame_before_a_lost_cancels_answer_is_checked_by_one_read_there() {
    let agent = focus_agent();
    let workshop = archiver(&agent);
    let frames = workshop.live_events("agent.archive_watch");
    workshop.replace_answer(
        "agent.archive_cancel",
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    archiving(&mut w, &workshop);
    // The Cancel reaches the workshop, and its answer waits while the
    // archive's final frame comes.
    workshop.hold();
    press_on(&mut w, CANCEL);
    let held = Arc::clone(&workshop);
    without_frames("the Cancel sent", move || {
        count(&held, "agent.archive_cancel") == 1
    });
    frames.send(done(&agent)).unwrap();
    w.until("the ending", |rt| drawn(rt, &words::saved_on("Workshop")));
    assert_eq!(
        workshop_key(&w, None),
        Conflict::OtherAttempt,
        "a frame while the Cancel is on its way settles nothing"
    );
    let reads = count(&workshop, "agent.archive_status");
    // The status read made for the lost answer says the archive ended.
    let ended: Value = serde_json::from_slice(&done(&agent)).unwrap();
    workshop.replace_reply_when("agent.archive_status", json!({}), &read_of(ended));
    workshop.answer();
    let held = Arc::clone(&workshop);
    w.until("one status read there for the lost Cancel", move |_| {
        count(&held, "agent.archive_status") == reads + 1
    });
    let agent_now = agent.clone();
    w.until("the key released", move |rt| {
        let key = Action::Cancel
            .conflict_key(
                &alfonso_core::panes::details_dialog::remote_actions::Pair {
                    member: WORKSHOP_BOX.into(),
                    fingerprint: WORKSHOP.into(),
                    pairing_id: None,
                },
                &agent_now,
                None,
            )
            .unwrap();
        rt.state.data.details_actions.in_flight.conflict(&key, None) == Conflict::Clear
    });
    w.idle();
    assert_eq!(
        count(&workshop, "agent.archive_status"),
        reads + 1,
        "one read"
    );
    assert_eq!(
        count(&workshop, "agent.archive_cancel"),
        1,
        "never sent again"
    );
    assert_eq!(count(&workshop, "agent.archive"), 1);
    assert!(drawn(&w.rt, &words::saved_on("Workshop")));
    assert!(archive_asked(&shed).is_empty());
    assert!(archive_asked(&w.here).is_empty());
}

/// A start on `workshop` whose answer is lost: it says so and keeps its key
/// for an explicit retry. Returns the start's request key.
fn lost_start(w: &mut Paired, workshop: &Arc<Recorder>) -> String {
    workshop.replace_answer(
        "agent.archive",
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    open_archive(w, &on_workshop_with_keys());
    let key = press_start(w, workshop, WORKSHOP, 1);
    w.until("the lost answer", |rt| drawn(rt, UNANSWERED));
    w.idle();
    assert_eq!(
        count(workshop, "agent.archive"),
        1,
        "never sent again by itself"
    );
    assert_eq!(workshop_key(w, None), Conflict::OtherAttempt, "held");
    assert_eq!(workshop_key(w, Some(&key)), Conflict::SameUnansweredRequest);
    key
}

#[test]
fn a_lost_start_stays_with_its_pairing_and_goes_again_there_only_on_a_fresh_press() {
    let agent = focus_agent();
    let workshop = archiver(&agent);
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    let key = lost_start(&mut w, &workshop);

    // The shed holds it now: the start stays with the workshop's pairing,
    // and the shed's confirmation is its own.
    let computers = [
        (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
        (SHED, SHED_BOX, Some(&shed)),
    ];
    w.hold_elsewhere(&agent, &computers, (SHED_BOX, "Shed"));
    w.until("the shed's confirmation", |rt| {
        drawn(rt, &words::remote_account_keys("Shed"))
    });
    w.idle();
    assert!(!drawn(&w.rt, UNANSWERED));
    let aside = w.rt.state.data.archives.set_aside(&agent);
    assert!(aside.is_some_and(|entry| entry.request == key));
    assert!(asked(&shed, "agent.archive").is_empty());
    assert_eq!(count(&workshop, "agent.archive"), 1);

    // It comes back to the workshop over a new link: the retry is offered
    // again once the workshop is read afresh, and nothing goes until a
    // press.
    let first = generation(&w, WORKSHOP).unwrap();
    let again = archiver(&agent);
    w.hold_elsewhere(
        &agent,
        &[
            (WORKSHOP, WORKSHOP_BOX, Some(&again)),
            (SHED, SHED_BOX, Some(&shed)),
        ],
        (WORKSHOP_BOX, "Workshop"),
    );
    w.until("the workshop's new link", |rt| {
        rt.state
            .data
            .computer_bindings
            .get(WORKSHOP)
            .is_some_and(|link| link.number != first)
    });
    let held = Arc::clone(&again);
    w.until("the retry after fresh reads there", move |rt| {
        drawn(rt, UNANSWERED)
            && held.answered("agent.archive_targets") >= 1
            && held.answered("agent.open_work") >= 1
    });
    w.idle();
    assert_eq!(count(&again, "agent.archive"), 0, "nothing until a press");
    let retried = press_start(&mut w, &again, WORKSHOP, 1);
    assert_eq!(retried, key, "the same request, to the same pairing");
    let under_way = agent.clone();
    w.until("the archive under way", move |rt| {
        rt.state
            .data
            .archives
            .get(&under_way)
            .is_some_and(|entry| matches!(entry.state, State::Accepted(_)))
    });
    w.idle();
    assert_eq!(count(&workshop, "agent.archive"), 1);
    assert_eq!(count(&again, "agent.archive"), 1);
    assert!(asked(&shed, "agent.archive").is_empty());
    assert!(asked(&w.here, "agent.archive").is_empty());
}

#[test]
fn a_computer_paired_again_never_inherits_a_lost_start() {
    let agent = focus_agent();
    let workshop = archiver(&agent);
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    let key = lost_start(&mut w, &workshop);

    // The workshop is paired again, under another fingerprint.
    let repaired = archiver(&agent);
    link_computers(&mut w, ("workshop-again", &repaired), &shed);
    w.until("the new pairing's confirmation", |rt| {
        drawn(rt, &on_workshop_with_keys()) && !drawn(rt, UNANSWERED)
    });
    w.idle();
    assert_eq!(count(&repaired, "agent.archive"), 0);
    let aside = w.rt.state.data.archives.set_aside(&agent);
    assert!(aside.is_some_and(|entry| entry.request == key));

    // A press there, once approvals are set up for that pairing, is a
    // request of its own.
    w.rt.update(|s, _| s.data.approval_keys.scene("workshop-again", ready()));
    let fresh = press_start(&mut w, &repaired, "workshop-again", 1);
    assert_ne!(fresh, key, "the old request never goes to the new pairing");
    assert_eq!(count(&workshop, "agent.archive"), 1);
    assert!(asked(&w.here, "agent.archive").is_empty());
}

#[test]
fn a_retry_of_one_computers_start_never_carries_to_another() {
    let agent = focus_agent();
    let workshop = archiver(&agent);
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    // A start of this computer's own whose answer was lost, with its
    // ticket, kept from before the workshop held the Alfonso.
    let lost = agent.clone();
    w.rt.update(move |s, _| {
        let held = s.agent(&lost).unwrap().clone();
        s.data
            .archives
            .lost_here(held, "here-key", Ticket::from("here-ticket".to_owned()));
    });
    w.idle();
    match entry_state(&w) {
        Some(State::Rejected(rejection)) => {
            assert!(
                rejection.retry.is_none(),
                "the retry and its ticket dropped"
            )
        }
        _ => panic!("the lost start is still said"),
    }
    open_archive(&mut w, &on_workshop_with_keys());
    let key = press_start(&mut w, &workshop, WORKSHOP, 1);
    assert_ne!(key, "here-key", "a new request, with no ticket");

    // The other way: the workshop's lost start doesn't follow the Alfonso
    // to this computer.
    let workshop = archiver(&agent);
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    let key = lost_start(&mut w, &workshop);
    w.hold_here(&agent);
    let shown = agent.clone();
    w.until("this computer holding it", move |rt| {
        rt.state.data.shown_source(&shown) == ShownSource::Local
    });
    w.idle();
    assert!(
        !drawn(&w.rt, UNANSWERED),
        "no retry of the workshop's start here"
    );
    let aside = w.rt.state.data.archives.set_aside(&agent);
    assert!(aside.is_some_and(|entry| entry.request == key));
    assert!(entry_state(&w).is_none());
    assert_eq!(count(&workshop, "agent.archive"), 1);
    assert!(asked(&w.here, "agent.archive").is_empty());
}

#[test]
fn an_archive_whose_computer_is_paired_again_says_it_cant_be_reached_and_asks_no_one_else() {
    let agent = focus_agent();
    let workshop = archiver(&agent);
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    archiving(&mut w, &workshop);
    let reads = count(&workshop, "agent.archive_status");

    // The workshop is paired again, under another fingerprint: the
    // archive's computer can't be reached, and neither the new pairing nor
    // this computer is asked in its place.
    let repaired = archiver(&agent);
    link_computers(&mut w, ("workshop-again", &repaired), &shed);
    w.until("the archive's computer gone", |rt| {
        drawn(rt, "Workshop can\u{2019}t be reached right now.")
    });
    w.idle();
    assert!(!shows(&w.rt, CANCEL), "no Cancel there");
    assert!(
        archive_asked(&repaired).is_empty(),
        "nothing asked of the new pairing"
    );
    assert!(archive_asked(&shed).is_empty());
    assert!(archive_asked(&w.here).is_empty());
    assert_eq!(count(&workshop, "agent.archive_status"), reads);
    assert_eq!(count(&workshop, "agent.archive"), 1);
}

#[test]
fn a_new_link_resumes_the_archive_only_once_a_status_read_of_it_answers_there() {
    let agent = focus_agent();
    let workshop = archiver(&agent);
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    archiving(&mut w, &workshop);
    // Synthetic: progress the new links' watches would show.
    let saving = bytes(&status(
        &agent,
        json!({"kind": "saving", "module": "magic-context"}),
    ));
    let saving_words = "Saving its summaries and notes";

    // A new link whose status read is about another archive (synthetic),
    // then one whose read is lost: neither is watched, nothing of either is
    // taken, and Cancel can't act.
    let wrong = archiver(&agent);
    wrong.replace_reply_when(
        "agent.archive_status",
        json!({}),
        &read_of(json!({"agent_id": agent, "cut_id": "another", "state": {"kind": "saving", "module": "magic-context"}})),
    );
    let lost = archiver(&agent);
    lost.replace_answer(
        "agent.archive_status",
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    for link in [&wrong, &lost] {
        link.events("agent.archive_watch", vec![saving.clone()]);
        let before = generation(&w, WORKSHOP).unwrap();
        link_computers(&mut w, (WORKSHOP, link), &shed);
        w.until("the workshop's new link", |rt| {
            rt.state
                .data
                .computer_bindings
                .get(WORKSHOP)
                .is_some_and(|now| now.number != before)
        });
        let held = Arc::clone(link);
        w.until("a status read over it", move |_| {
            held.answered("agent.archive_status") >= 1
        });
        w.idle();
        assert!(
            !link.watching_method("agent.archive_watch"),
            "no watch before a read of this archive answers"
        );
        let shown = agent.clone();
        assert!(!followed_over_current_link(&w.rt, &shown));
        assert!(!drawn(&w.rt, saving_words));
        let which = window(&w, None);
        let press = crate::dialog::details::archive::drawn_cancel(&w.rt.state, which)
            .expect("Cancel drawn");
        press_stale(&mut w, &*press);
        assert!(
            crate::gate::take_authorized().is_empty(),
            "Cancel can't act"
        );
        assert_eq!(count(link, "agent.archive_cancel"), 0);
    }

    // A new link whose read answers for this archive: it resumes there, and
    // one press cancels it there.
    let good = archiver(&agent);
    good.events("agent.archive_watch", vec![saving.clone()]);
    link_computers(&mut w, (WORKSHOP, &good), &shed);
    let shown = agent.clone();
    w.until("the archive resumed over the new link", move |rt| {
        followed_over_current_link(rt, &shown) && shows(rt, CANCEL) && drawn(rt, saving_words)
    });
    assert!(good.watching_method("agent.archive_watch"));
    crate::gate::take_authorized();
    press_on(&mut w, CANCEL);
    let held = Arc::clone(&good);
    w.until("the Cancel over the new link", move |_| {
        count(&held, "agent.archive_cancel") == 1
    });
    cancelled(&good, 1);
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press, one change");
    assert_eq!(authorized[0].kind, "agent.archive_cancel");
    w.idle();
    for (recorder, starts) in [(&workshop, 1), (&wrong, 0), (&lost, 0), (&good, 0)] {
        assert_eq!(count(recorder, "agent.archive"), starts);
    }
    for recorder in [&workshop, &wrong, &lost] {
        assert_eq!(count(recorder, "agent.archive_cancel"), 0);
    }
    assert!(archive_asked(&shed).is_empty());
}

/// Puts an archive of the window's Alfonso in place: this computer's own
/// under `cut`, at a stage before its end (synthetic).
fn archive_here(w: &mut Paired, cut: &str) {
    let (agent, cut) = (w.agent.clone(), cut.to_owned());
    w.rt.update(move |s, _| {
        let alfonso = s.agent(&agent).unwrap().clone();
        let mut held = Accepted::new(cut.clone(), agent.clone());
        held.apply(Status {
            cut_id: cut,
            agent_id: agent,
            state: Stage::Freezing,
            kept_chat_copy: false,
        });
        s.data.archives.show_recording(alfonso, "Desk".into(), held);
    });
}

/// Puts the workshop's archive of the window's Alfonso under `cut` in
/// place, as its accepted start leaves it, over the workshop's link now.
fn archive_on_workshop(w: &mut Paired, cut: &str) {
    let (agent, cut) = (w.agent.clone(), cut.to_owned());
    w.rt.update(move |s, _| {
        let alfonso = s.agent(&agent).unwrap().clone();
        let origin = Origin {
            link: ComputerLink {
                pair: alfonso_core::panes::details_dialog::remote_actions::Pair {
                    member: WORKSHOP_BOX.into(),
                    fingerprint: WORKSHOP.into(),
                    pairing_id: None,
                },
                generation: s.data.computer_bindings.get(WORKSHOP).unwrap().number,
            },
            name: Some("Workshop".into()),
        };
        let request = format!("start-{cut}");
        start_paired(s, alfonso, origin, request.clone());
        changed(
            &mut s.data,
            &agent,
            Action::ConfirmArchive,
            &request,
            &Outcome::Done(Done::Archiving(Started { cut_id: cut })),
        );
    });
    let shown = w.agent.clone();
    w.until("the workshop's archive followed", move |rt| {
        followed_over_current_link(rt, &shown) && shows(rt, CANCEL)
    });
}

/// Presses the Cancel `stale` as a control drawn earlier would.
fn press_stale(w: &mut Paired, stale: &dyn Fn(&mut App, &mut rune::Tx)) {
    crate::gate::take_authorized();
    w.rt.update(|s, tx| stale(s, tx));
    w.idle();
}

/// Whether the archive kept now has no Cancel pressed under it.
fn no_cancel_pressed(w: &Paired) -> bool {
    matches!(entry_state(w), Some(State::Accepted(held))
        if matches!(held.cancel, crate::source::archive::Cancel::Idle))
}

#[test]
fn a_cancel_drawn_for_the_workshops_archive_never_acts_on_another() {
    const OTHER: &str = "33333333333333333333333333333333";
    let agent = focus_agent();
    let workshop = archiver(&agent);
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    archiving(&mut w, &workshop);
    let which = window(&w, None);
    let stale =
        crate::dialog::details::archive::drawn_cancel(&w.rt.state, which).expect("a Cancel drawn");

    // This computer's own archive, under the same id, takes its place.
    archive_here(&mut w, CUT);
    press_stale(&mut w, &*stale);
    assert!(crate::gate::take_authorized().is_empty(), "no press passes");
    assert!(no_cancel_pressed(&w));

    // Another of the workshop's archives takes its place.
    workshop.replace_reply_when(
        "agent.archive_status",
        json!({}),
        &read_of(json!({"agent_id": agent, "cut_id": OTHER, "state": {"kind": "freezing"}})),
    );
    archive_on_workshop(&mut w, OTHER);
    press_stale(&mut w, &*stale);
    assert!(crate::gate::take_authorized().is_empty(), "no press passes");
    assert!(no_cancel_pressed(&w));
    assert_eq!(count(&workshop, "agent.archive_cancel"), 0);

    // A Cancel drawn now cancels the archive it shows, once.
    press_on(&mut w, CANCEL);
    let held = Arc::clone(&workshop);
    w.until("the Cancel on the workshop", move |_| {
        count(&held, "agent.archive_cancel") == 1
    });
    let (params, _) = asked(&workshop, "agent.archive_cancel").remove(0);
    assert_eq!(params["cut_id"], json!(OTHER));
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn a_cancel_drawn_for_this_computers_archive_never_acts_on_a_paired_one() {
    let agent = focus_agent();
    let workshop = archiver(&agent);
    let shed = archiver(&agent);
    let mut w = held_on(&workshop, &shed);
    archive_here(&mut w, CUT);
    press_on(&mut w, "details-archiving");
    w.until("this computer's archive with its Cancel", |rt| {
        shows(rt, CANCEL)
    });
    let which = window(&w, None);
    let stale =
        crate::dialog::details::archive::drawn_cancel(&w.rt.state, which).expect("a Cancel drawn");

    // The workshop's archive, under the same id, takes its place.
    archive_on_workshop(&mut w, CUT);
    press_stale(&mut w, &*stale);
    assert!(crate::gate::take_authorized().is_empty(), "no press passes");
    assert!(no_cancel_pressed(&w));
    assert_eq!(count(&workshop, "agent.archive_cancel"), 0);

    // A Cancel drawn now cancels it on the workshop, once.
    crate::gate::take_authorized();
    press_on(&mut w, CANCEL);
    let held = Arc::clone(&workshop);
    w.until("the Cancel on the workshop", move |_| {
        count(&held, "agent.archive_cancel") == 1
    });
    cancelled(&workshop, 1);
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert!(authorized[0].target.contains(WORKSHOP));
}
