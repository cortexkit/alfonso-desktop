//! Turning on backup from the page of this computer, in a window with no
//! screen: each press goes out once through the input gate, a lost answer is
//! settled by engram's own state, and every window shows the same attempt.

use alfonso_core::panes::backup::attempt::{CHECKING, Press};
use alfonso_core::panes::backup::setup::{Limit, Start};
use alfonso_core::wire::backup::{THIS_COMPUTER, setup_cancel_operation};

use super::*;

const TURN_ON: &str = "button:setup-turn-on";
const USE_BACKUPS: &str = "button:setup-use-backups";
const CANCEL: &str = "button:setup-cancel";
const CALLS: [Op; 3] = [Op::BackupEnable, Op::BackupJoin, Op::BackupEnableCancel];

/// The overview of an account that is invited to cloud backup: any other is
/// offered no first backup.
fn overview(mut setup: Value) -> Value {
    setup["invitation"] = json!("invited");
    json!({"state": "off", "sentence": "Backup is off on this computer.", "setup": setup})
}

fn answered(setup: Value) -> Answer {
    Ok(serde_json::to_vec(&json!({"result": {"setup": setup}})).unwrap())
}

/// The answer to a read of the overview.
fn read_back(setup: Value) -> Answer {
    Ok(serde_json::to_vec(&json!({"result": overview(setup)})).unwrap())
}

fn refused(code: &str, setup: Value) -> Answer {
    Err(CallError::Module(subc_protocol::ErrorBody {
        code: code.into(),
        message: "engram's own words".into(),
        detail: Some(json!({"message": "engram's own words", "setup": setup})),
    }))
}

fn lost() -> Answer {
    Err(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
        "the answer was lost",
    ))))
}

/// A window on the place whose watch shows `setup`, its gate settled.
fn page(engram: &Engram, setup: Value) -> Runtime<App> {
    if matches!(
        setup["state"].as_str(),
        Some("off" | "needs_recovery_key" | "needs_account" | "waiting_for_person")
    ) {
        *engram.outside.lock().unwrap() = true;
    }
    engram.overview(overview(setup));
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        s.pin_sample_time(scenes::NOW);
        settle_gate(s, FIRST);
        engram.install(s);
        s.show_view_keyed(alfonso_core::panes::backup::TITLE);
    });
    until(&mut rt, |rt| boxed(rt, "backup-setup").is_some());
    settle(&mut rt, 3);
    take_attempted();
    take_authorized();
    rt
}

/// A press a while after the last one, so that it isn't a double click.
fn press(rt: &mut Runtime<App>, id: &str) {
    rt.update(|s, _| gate_later(s, 1.));
    rt.frame(1.);
    let at = boxed(rt, id).unwrap_or_else(|| panic!("{id} is drawn"));
    click(rt, at);
    settle(rt, 3);
}

/// Everything sent that turns on backup or stops that.
fn sent(engram: &Engram) -> Vec<(Op, Value)> {
    engram
        .sent
        .lock()
        .unwrap()
        .iter()
        .filter(|(op, _)| CALLS.contains(op))
        .cloned()
        .collect()
}

#[test]
fn backup_that_is_off_offers_nothing_to_pause_and_no_limit_to_change() {
    let engram = Engram::default();
    let mut rt = page(&engram, json!({"state": "off"}));
    assert!(boxed(&rt, TURN_ON).is_some());
    for id in ["button:pause", "limit", "button:limit-change"] {
        assert_eq!(boxed(&rt, id), None, "{id}");
    }
    rt.update(|s, _| gate_later(s, 1.));
    rt.key(KeyEvent {
        key: Key::Text("p".into()),
        mods: Mods::default(),
    });
    settle(&mut rt, 3);
    assert!(take_attempted().is_empty());

    let on = json!({"state": "up_to_date", "setup": {"state": "on"}});
    rt.update(move |s, _| notice(s, on));
    until(&mut rt, |rt| boxed(rt, "button:pause").is_some());
    assert_boxes(&rt, &["limit", "button:limit-change"]);
}

#[test]
fn backup_turning_on_one_press_sends_one_call_with_the_limit_shown() {
    let engram = Engram::default();
    let mut rt = page(&engram, json!({"state": "off"}));
    rt.update(|s, tx| {
        own_mut(s, tx.window_key()).setup_choice.limit = Limit::TwentyFive;
    });
    settle(&mut rt, 2);
    engram.answer(answered(json!({
        "state": "waiting_for_person", "requestKey": "engram's copy of the key",
    })));
    press(&mut rt, TURN_ON);
    until(&mut rt, |rt| shows(rt, "Verify it’s you"));
    settle(&mut rt, 5);
    let sent = sent(&engram);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, Op::BackupEnable);
    assert_eq!(sent[0].1["quotaBytes"], json!(25_000_000_000u64));
    assert!(!sent[0].1["requestKey"].as_str().unwrap().is_empty());
    let on = Press::Start(Start::TurnOn {
        quota_bytes: 25_000_000_000,
    });
    assert_eq!(take_authorized(), [on.operation(THIS_COMPUTER)]);
    assert_shows(&rt, &["Turning on backup"]);
    assert!(engram.sent(Op::BackupOverview).is_empty());
}

#[test]
fn backup_turning_on_a_scripted_a_fresh_or_a_held_press_sends_nothing() {
    for case in ["scripted", "just activated", "held return"] {
        let engram = Engram::default();
        let mut rt = page(&engram, json!({"state": "off"}));
        rt.update(|s, _| match case {
            "scripted" => gate_of(s, FIRST).look_only(),
            "just activated" => {
                let now = alfonso_desktop::gate::now(s);
                let mut gate = Gate::default();
                gate.set_active(0, true, now);
                *gate_of(s, FIRST) = gate;
            }
            _ => {}
        });
        if case == "held return" {
            for _ in 0..60 {
                if rt
                    .elements()
                    .iter()
                    .any(|element| element.focused && element.test_id.as_deref() == Some(TURN_ON))
                {
                    break;
                }
                rt.key(KeyEvent {
                    key: Key::Tab,
                    mods: Mods::default(),
                });
                rt.frame(0.);
            }
            rt.repeat_key(KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            });
            rt.frame(0.);
        } else {
            // No time passes: the window was activated right before.
            let at = boxed(&rt, TURN_ON).unwrap();
            click(&mut rt, at);
        }
        settle(&mut rt, 4);
        assert!(sent(&engram).is_empty(), "{case} sent a call");
        assert_eq!(take_authorized(), [], "{case}");
        assert!(rt.state.data.backup.setup.can_press(), "{case}");
    }
}

#[test]
fn backup_turning_on_a_lost_answer_reads_the_overview_and_a_second_press_keeps_the_key() {
    let engram = Engram::default();
    let mut rt = page(&engram, json!({"state": "off"}));
    engram.answer(lost());
    engram.answer(read_back(json!({"state": "off"})));
    press(&mut rt, TURN_ON);
    until(&mut rt, |rt| rt.state.data.backup.setup.can_press());
    settle(&mut rt, 10);
    assert_eq!(sent(&engram).len(), 1, "nothing goes again by itself");
    assert_eq!(engram.sent(Op::BackupOverview).len(), 1);
    assert!(!shows(&rt, CHECKING));
    assert_shows(&rt, &["Turn on backup"]);
    engram.answer(answered(json!({"state": "setting_up"})));
    press(&mut rt, TURN_ON);
    until(&mut rt, |rt| shows(rt, "Setting up…"));
    let sent = sent(&engram);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0], sent[1], "the same key and the same limit");
}

#[test]
fn backup_turning_on_a_lost_answer_that_did_start_shows_what_engram_says() {
    let engram = Engram::default();
    let mut rt = page(&engram, json!({"state": "off"}));
    engram.answer(lost());
    engram.answer(read_back(json!({
        "state": "waiting_for_person", "requestKey": "arrived",
    })));
    press(&mut rt, TURN_ON);
    until(&mut rt, |rt| shows(rt, "Verify it’s you"));
    settle(&mut rt, 5);
    assert_eq!(sent(&engram).len(), 1);
}

#[test]
fn backup_turning_on_already_running_and_too_late_show_engrams_own_setup() {
    let engram = Engram::default();
    let mut rt = page(&engram, json!({"state": "off"}));
    engram.answer(refused(
        "already_running",
        json!({"state": "waiting_for_person", "requestKey": "from the phone"}),
    ));
    press(&mut rt, TURN_ON);
    until(&mut rt, |rt| shows(rt, "Verify it’s you"));
    assert_eq!(boxed(&rt, "setup-line"), None);
    engram.answer(refused(
        "too_late",
        json!({"state": "setting_up", "requestKey": "from the phone"}),
    ));
    press(&mut rt, CANCEL);
    until(&mut rt, |rt| shows(rt, "Setting up…"));
    assert_eq!(boxed(&rt, "setup-line"), None);
    // It was started from another device, so the cancel names no key.
    assert_eq!(engram.sent(Op::BackupEnableCancel), [json!({})]);
    assert!(engram.sent(Op::BackupOverview).is_empty());
}

#[test]
fn backup_turning_on_using_the_accounts_backups_names_the_computer_that_helps() {
    let engram = Engram::default();
    let setup = json!({
        "state": "needs_approval",
        "firstComputer": {"name": "Studio"},
        "computers": [{"id": "1", "name": "Studio", "state": "ready"}],
    });
    let mut rt = page(&engram, setup);
    engram.answer(refused("computer_away", json!({"state": "needs_approval"})));
    press(&mut rt, USE_BACKUPS);
    until(&mut rt, |rt| {
        shows(rt, "Studio isn’t answering right now. Nothing changed.")
    });
    // The refusal's own setup has no list, and doesn't replace this one.
    assert_boxes(&rt, &[USE_BACKUPS]);
    let sent = sent(&engram);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, Op::BackupJoin);
    let params = sent[0].1.as_object().unwrap();
    assert_eq!(params.len(), 2);
    assert_eq!(params["computer"], "1");
    assert!(!params["requestKey"].as_str().unwrap().is_empty());
    assert_eq!(take_authorized(), [join("1")]);
}

/// What a press that uses the backups with `computer`'s help authorises.
fn join(computer: &str) -> alfonso_core::gate::Operation {
    Press::Start(Start::Join {
        computer: computer.into(),
    })
    .operation(THIS_COMPUTER)
}

// ---- A computer whose backup entry is shared with a copied one ----

const OWN_BACKUP: &str = "button:setup-own-backup";

/// One `copied.json` record's `reply` JSON, as it went over the wire.
fn copied_reply(name: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/engram-backup-join-v1/copied.json"
    ))
    .unwrap();
    all[name]["reply"].clone()
}

/// A window on the place showing the recorded `copied` overview `sample`,
/// its gate settled, and the record kept for `sent` and `press`.
fn copied_page(engram: &Engram, sample: &str) -> Runtime<App> {
    // `engram.overview` feeds the watch, which carries the value bare.
    let overview = copied_reply(sample)["result"].clone();
    engram.overview(overview);
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        s.pin_sample_time(scenes::NOW);
        settle_gate(s, FIRST);
        engram.install(s);
        s.show_view_keyed(alfonso_core::panes::backup::TITLE);
    });
    until(&mut rt, |rt| boxed(rt, OWN_BACKUP).is_some());
    settle(&mut rt, 4);
    take_attempted();
    take_authorized();
    rt
}

/// All non-exiting text drawn inside the local setup card.
fn card_texts(rt: &Runtime<App>) -> Vec<String> {
    let elements = rt.elements();
    let root = elements
        .iter()
        .find(|e| e.test_id.as_deref() == Some("backup-setup") && !e.exiting)
        .unwrap();
    let prefix = format!("{}/", root.path);
    elements
        .into_iter()
        .filter(|e| !e.exiting && e.path.starts_with(&prefix))
        .filter_map(|e| e.text)
        .collect()
}

fn key_enter(rt: &mut Runtime<App>) {
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.);
    rt.key_up(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

/// One press of "Give this computer its own backup", by pointer or by
/// keyboard, passes the input gate once and sends `engram.backup_join` with
/// `requestKey` alone — never a `computer`.
#[test]
fn backup_copied_one_press_by_pointer_or_key_sends_one_join_without_computer() {
    for by_key in [false, true] {
        let engram = Engram::default();
        engram.answer(Ok(
            serde_json::to_vec(&copied_reply("join_copied_twice")).unwrap()
        ));
        let mut rt = copied_page(&engram, "overview_copied");
        assert_shows(
            &rt,
            &[
                "Paused",
                "This computer looks like a copy of another one",
                "Give this computer its own backup",
                alfonso_core::panes::computer_check::badge(),
            ],
        );
        assert!(!shows(&rt, "Turning on backup"));
        // The amber dot of "Paused", never the red of an error.
        assert!(
            rt.elements()
                .iter()
                .any(|e| { !e.exiting && e.fill == rt.state.palette.warn && e.rect[2] == 8. })
        );

        rt.update(|s, _| gate_later(s, 1.));
        rt.frame(1.);
        if by_key {
            for _ in 0..80 {
                if rt
                    .elements()
                    .iter()
                    .any(|e| e.focused && !e.exiting && e.test_id.as_deref() == Some(OWN_BACKUP))
                {
                    break;
                }
                rt.key(KeyEvent {
                    key: Key::Tab,
                    mods: Mods::default(),
                });
                rt.frame(0.);
            }
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| { e.focused && e.test_id.as_deref() == Some(OWN_BACKUP) }),
                "Tab reached the own-backup button"
            );
            key_enter(&mut rt);
        } else {
            let at = boxed(&rt, OWN_BACKUP).unwrap();
            click(&mut rt, at);
        }
        until(&mut rt, |rt| {
            shows(rt, "Answer the question on this computer.")
        });
        settle(&mut rt, 5);

        let sent = sent(&engram);
        assert_eq!(sent.len(), 1, "by_key={by_key}: exactly one call");
        assert_eq!(sent[0].0, Op::BackupJoin);
        let params = sent[0].1.as_object().unwrap();
        assert_eq!(params.len(), 1, "only requestKey, no computer: {params:?}");
        assert!(params["requestKey"].as_str().is_some_and(|k| !k.is_empty()));
        assert_eq!(
            take_authorized(),
            [Press::Start(Start::Own).operation(THIS_COMPUTER)],
            "by_key={by_key}"
        );
        assert_eq!(take_attempted().len(), 1);

        let texts = card_texts(&rt);
        assert!(texts.iter().any(|t| t == "Verify it’s you"));
        assert!(
            texts
                .iter()
                .any(|t| t == "Answer the question on this computer.")
        );
        assert!(texts.iter().all(|t| !t.contains("phone")), "{texts:?}");
        assert!(texts.iter().all(|t| !t.contains("Open until")), "{texts:?}");
        assert!(shows(&rt, "Paused"));
        assert!(!shows(&rt, "Turning on backup"));
    }
}

/// While the question is open, `already_running` with `detail.setup` shows
/// that state with no error and owes no overview read. A lost answer reads
/// the overview once and never sends the join again by itself.
#[test]
fn backup_copied_already_running_and_lost_answer_follow_the_setup_rules() {
    let engram = Engram::default();
    let other = copied_reply("join_copied_other_key");
    engram.answer(Err(CallError::Module(subc_protocol::ErrorBody {
        code: other["code"].as_str().unwrap().into(),
        message: other["message"].as_str().unwrap().into(),
        detail: other.get("detail").cloned(),
    })));
    let mut rt = copied_page(&engram, "overview_copied");
    press(&mut rt, OWN_BACKUP);
    until(&mut rt, |rt| {
        shows(rt, "Answer the question on this computer.")
    });
    assert_eq!(sent(&engram).len(), 1);
    assert_eq!(engram.sent(Op::BackupOverview), Vec::<Value>::new());
    assert!(!shows(&rt, "It didn’t work. Try again in a minute."));

    // A lost answer is settled by one read of the overview, not a repeat.
    let engram = Engram::default();
    engram.answer(lost());
    engram.answer(Ok(serde_json::to_vec(&copied_reply(
        "overview_copied_question",
    ))
    .unwrap()));
    let mut rt = copied_page(&engram, "overview_copied");
    press(&mut rt, OWN_BACKUP);
    until(&mut rt, |rt| {
        shows(rt, "Answer the question on this computer.") && rt.state.data.backup.setup.can_press()
    });
    settle(&mut rt, 8);
    assert_eq!(
        sent(&engram).len(),
        1,
        "nothing goes again after a lost answer"
    );
    assert_eq!(
        engram.sent(Op::BackupOverview).len(),
        1,
        "one overview read"
    );
}

/// After a "no", the button rests off in its place for 30 seconds on the
/// monotonic clock and comes back with no movement and no new send.
#[test]
fn backup_copied_after_a_no_the_button_rests_30_seconds_and_comes_back_in_place() {
    let engram = Engram::default();
    engram.answer(Ok(serde_json::to_vec(&json!({
        "result": {"setup": copied_reply("overview_copied_declined")["result"]["setup"]},
    }))
    .unwrap()));
    let mut rt = copied_page(&engram, "overview_copied");
    let card0 = boxed(&rt, "backup-setup").unwrap();
    let button0 = boxed(&rt, OWN_BACKUP).unwrap();
    press(&mut rt, OWN_BACKUP);
    until(&mut rt, |rt| {
        shows(rt, "You said no. You can try again in a moment.")
    });
    settle(&mut rt, 3);
    let is_disabled = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| e.test_id.as_deref() == Some(OWN_BACKUP))
            .unwrap()
            .disabled
    };
    assert!(is_disabled(&rt));
    assert_eq!(boxed(&rt, "backup-setup").unwrap(), card0);
    assert_eq!(boxed(&rt, OWN_BACKUP).unwrap(), button0);

    // Still inside the 30 seconds: pressing sends and authorises nothing.
    rt.frame(20.);
    rt.frame(0.);
    assert!(is_disabled(&rt));
    take_attempted();
    let at = boxed(&rt, OWN_BACKUP).unwrap();
    click(&mut rt, at);
    settle(&mut rt, 3);
    assert_eq!(sent(&engram).len(), 1);
    assert!(take_attempted().is_empty());
    assert_shows(&rt, &["You said no. You can try again in a moment."]);

    // Past 30 seconds from the answer: the button is back and nothing moved.
    rt.frame(12.);
    until(&mut rt, |rt| !is_disabled(rt));
    settle(&mut rt, 3);
    assert_shows(&rt, &["You said no. Nothing changed."]);
    assert!(!shows(&rt, "You can try again in a moment."));
    assert_eq!(boxed(&rt, OWN_BACKUP).unwrap(), button0);
    assert_eq!(boxed(&rt, "backup-setup").unwrap(), card0);
    assert_eq!(
        sent(&engram).len(),
        1,
        "coming back sends nothing by itself"
    );
}

#[test]
fn backup_copied_nobody_can_confirm_says_it_once_and_keeps_button_ready() {
    let engram = Engram::default();
    let rt = copied_page(&engram, "overview_copied_nobody_can_confirm");
    assert_shows(
        &rt,
        &["This computer can’t ask you to verify it’s you, so nothing was changed."],
    );
    let texts = card_texts(&rt);
    assert!(texts.iter().all(|t| !t.contains("phone")), "{texts:?}");
    let button = rt
        .elements()
        .into_iter()
        .find(|e| e.test_id.as_deref() == Some(OWN_BACKUP))
        .unwrap();
    assert!(!button.disabled);
}

/// Two computers disagree with this one, one after the other. Each press asks
/// the one the card names, under a key of its own, and the card says what is
/// left to do.
#[test]
fn backup_a_removed_computer_tries_the_next_one_after_a_disagreement() {
    let computers = json!([
        {"id": "home", "name": "Home Desk", "state": "ready"},
        {"id": "work", "name": "Work Desk", "state": "ready"},
    ]);
    let engram = Engram::default();
    let mut rt = page(&engram, json!({"state": "removed", "computers": computers}));
    assert_shows(
        &rt,
        &[
            "This computer was removed from your backups.",
            "Home Desk hands over the backup keys.",
        ],
    );
    let disagree = |rt: &mut Runtime<App>, key: &Value, list: Option<&Value>| {
        let mut setup = json!({
            "state": "removed", "reason": "computers_disagree", "requestKey": key,
        });
        if let Some(list) = list {
            setup["computers"] = list.clone();
        }
        rt.update(move |s, _| notice(s, overview(setup)));
    };
    let reason = "These two computers know different histories of your account, so nothing was changed. Try another computer.";

    engram.answer(answered(json!({"state": "setting_up"})));
    press(&mut rt, USE_BACKUPS);
    until(&mut rt, |rt| shows(rt, "Setting up…"));
    let key = sent(&engram)[0].1["requestKey"].clone();
    disagree(&mut rt, &key, None);
    until(&mut rt, |rt| shows(rt, reason));
    // The list on the page is the one from before the attempt: the button is
    // in its place and does nothing until engram gives a new one.
    take_attempted();
    press(&mut rt, USE_BACKUPS);
    assert_eq!(sent(&engram).len(), 1);
    assert!(take_attempted().is_empty());

    disagree(&mut rt, &key, Some(&computers));
    until(&mut rt, |rt| rt.state.data.backup.setup.helper().is_some());
    settle(&mut rt, 3);
    assert_shows(&rt, &[reason, "Work Desk hands over the backup keys."]);
    engram.answer(answered(json!({"state": "setting_up"})));
    press(&mut rt, USE_BACKUPS);
    until(&mut rt, |rt| shows(rt, "Setting up…"));
    let second = sent(&engram)[1].1.clone();
    assert_ne!(second["requestKey"], key);
    assert_eq!(second["computer"], "work");
    assert_eq!(take_authorized(), [join("home"), join("work")]);

    disagree(&mut rt, &second["requestKey"], Some(&computers));
    until(&mut rt, |rt| boxed(rt, "button:setup-ask-again").is_some());
    assert_shows(
        &rt,
        &[
            "These two computers know different histories of your account, so nothing was changed. Run ck doctor --issue to report it.",
            "ck doctor --issue",
            "Try again",
            "Home Desk hands over the backup keys.",
        ],
    );
    assert_eq!(boxed(&rt, USE_BACKUPS), None);
    assert_eq!(sent(&engram).len(), 2);
}

/// A new computer of an account that gets its invitation while the page is
/// open. Every read of what a backup holds is refused until there is one; that
/// refusal says as much as an empty list, and the card comes.
#[test]
fn backup_an_invited_computer_without_a_backup_is_offered_its_first() {
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/engram-backup-invitation-v1-pretag/invitation.json"
    ))
    .unwrap();
    let not_invited = recorded["replies"]["not_invited"]["reply"]["result"].clone();
    let engram = Engram::default();
    *engram.outside.lock().unwrap() = true;
    engram.overview(not_invited);
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        s.pin_sample_time(scenes::NOW);
        engram.install(s);
        s.show_view_keyed(alfonso_core::panes::backup::TITLE);
    });
    until(&mut rt, |rt| {
        shows(rt, "Cloud backup is by invitation for now")
    });
    assert!(boxed(&rt, TURN_ON).is_none());
    let invited = before_the_first("backup.overview").unwrap();
    rt.update(move |s, _| notice(s, invited));
    until(&mut rt, |rt| boxed(rt, TURN_ON).is_some());

    // Once it is on, what was refused is read at once.
    *engram.outside.lock().unwrap() = false;
    let on = json!({"state": "behind", "setup": {"state": "on"}});
    rt.update(move |s, _| notice(s, on));
    until(&mut rt, |rt| shows(rt, "Today 08:00"));
    assert!(boxed(&rt, TURN_ON).is_none());
}

/// What Backup and Restore says after a computer changed accounts: why it
/// stopped stands on the page in its words, and nothing offers the backups
/// of the account that the computer left. Back in that account, backup goes
/// on without a word.
#[test]
fn backup_recorded_account_changes_say_why_it_stopped() {
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/engram-own-account-v1-pretag/account-changed.json"
    ))
    .unwrap();
    for (case, stopped) in [
        ("left_in_no_account", true),
        ("another_account_without_backup", true),
        ("another_account_with_backup", true),
        ("back_in_backup_account", false),
    ] {
        let reply = recorded["replies"][case]["reply"]["result"].clone();
        let engram = Engram::default();
        *engram.outside.lock().unwrap() = stopped;
        engram.overview(reply.clone());
        let mut rt = window_of((1400., 900.));
        rt.update(|s, _| {
            s.pin_sample_time(scenes::NOW);
            engram.install(s);
            s.show_view_keyed(alfonso_core::panes::backup::TITLE);
        });
        match reply["sentence"].as_str() {
            Some(why) => until(&mut rt, |rt| shows(rt, why)),
            None => until(&mut rt, |rt| shows(rt, "Today 08:00")),
        }
        settle(&mut rt, 3);
        assert_eq!(reply["sentence"].is_string(), stopped, "{case}");
        assert_eq!(boxed(&rt, USE_BACKUPS), None, "{case}");
    }
}

/// Whether there is a backup isn't known while the restore points can't be
/// read for another reason, so no first one is offered.
#[test]
fn backup_unreadable_restore_points_offer_no_first_backup() {
    let engram = Engram::default();
    engram.refuses.lock().unwrap().push(Op::BackupList);
    engram.overview(overview(json!({"state": "off"})));
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        s.pin_sample_time(scenes::NOW);
        engram.install(s);
        s.show_view_keyed(alfonso_core::panes::backup::TITLE);
    });
    until(&mut rt, |rt| boxed(rt, "points").is_some());
    assert!(boxed(&rt, TURN_ON).is_none());
}

#[test]
fn backup_turning_on_ends_in_the_usual_page() {
    let engram = Engram::default();
    let mut rt = page(&engram, json!({"state": "setting_up", "requestKey": "a"}));
    assert_eq!(boxed(&rt, "points"), None);
    let on = json!({"state": "behind", "setup": {"state": "on"}});
    rt.update(move |s, _| notice(s, on));
    until(&mut rt, |rt| boxed(rt, "points").is_some());
    assert_eq!(boxed(&rt, "backup-setup"), None);
    assert_shows(&rt, &["Backup is on. The first backup is running."]);
    assert_boxes(&rt, &["button:pause"]);
    let done = json!({
        "state": "up_to_date", "lastBackupAt": scenes::SAMPLED, "setup": {"state": "on"},
    });
    rt.update(move |s, _| notice(s, done));
    until(&mut rt, |rt| {
        shows(rt, "Up to date · last backup today at 08:00")
    });
}

/// Both windows show one attempt, and while the first one's call is out a
/// press in the second sends nothing.
#[test]
fn backup_turning_on_two_windows_show_one_attempt() {
    let (mut rt, b) = two_windows();
    let engram = Engram::default();
    *engram.outside.lock().unwrap() = true;
    engram.overview(overview(json!({"state": "off"})));
    rt.update(|s, _| {
        engram.install(s);
        for window in s.windows.ids() {
            let place = alfonso_desktop::views::place_key(alfonso_core::panes::backup::TITLE);
            s.show_view_in(window, place);
            settle_gate(s, window);
        }
    });
    let both = |rt: &mut Runtime<App>, words: &str| {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            settle(rt, 2);
            let second = rt
                .with_window(&b, |window| {
                    settle(window, 2);
                    shows(window, words)
                })
                .unwrap();
            if second && shows(rt, words) {
                return;
            }
            assert!(Instant::now() < deadline, "not in both windows: {words}");
        }
    };
    both(&mut rt, "Turn on backup");
    // The first window's call goes out and isn't answered yet.
    let call = std::rc::Rc::new(std::cell::RefCell::new(None));
    let out = call.clone();
    rt.update(move |s, _| {
        let press = Press::Start(Start::TurnOn {
            quota_bytes: Limit::Fifty.bytes(),
        });
        *out.borrow_mut() = s.data.backup.setup.press(press, || "first".into());
    });
    both(&mut rt, "Turning on…");
    rt.with_window(&b, |window| {
        let at = boxed(window, TURN_ON).unwrap();
        click(window, at);
        settle(window, 3);
    })
    .unwrap();
    in_window(&mut rt, &b, |s, tx| {
        super::super::setup::press_turn_on(s, tx)
    });
    settle(&mut rt, 3);
    assert!(sent(&engram).is_empty(), "the second window sent a call");
    let call = call.borrow_mut().take().unwrap();
    rt.update(move |s, _| {
        s.data
            .backup
            .setup
            .answered(&call, Err(alfonso_core::wire::backup::Failure::Unreadable));
    });
    both(&mut rt, CHECKING);
}

#[test]
fn backup_turning_on_cancel_is_one_operation_too() {
    let engram = Engram::default();
    let mut rt = page(
        &engram,
        json!({"state": "waiting_for_person", "requestKey": "a"}),
    );
    engram.answer(answered(json!({
        "state": "off", "reason": "cancelled", "requestKey": "a",
    })));
    press(&mut rt, CANCEL);
    until(&mut rt, |rt| shows(rt, "Cancelled. Nothing changed."));
    assert_eq!(take_authorized(), [setup_cancel_operation(THIS_COMPUTER)]);
    assert_eq!(sent(&engram).len(), 1);
}

// ---- The buttons that lead elsewhere ----

fn place(rt: &Runtime<App>) -> String {
    rt.state.view_of(FIRST).template_name().to_owned()
}

#[test]
fn backup_turning_on_sign_in_and_pair_open_computers_and_send_nothing() {
    for (setup, id) in [
        (json!({"state": "needs_account"}), "button:setup-sign-in"),
        (
            json!({
                "state": "needs_approval", "computers": [],
                "firstComputer": {"name": "Studio"},
            }),
            "button:setup-pair",
        ),
    ] {
        let engram = Engram::default();
        let mut rt = page(&engram, setup);
        press(&mut rt, id);
        until(&mut rt, |rt| {
            place(rt) == alfonso_desktop::views::COMPUTERS_PLACE
        });
        assert!(sent(&engram).is_empty(), "{id}");
        assert_eq!(take_authorized(), [], "{id}");
    }
}

#[test]
fn backup_turning_on_create_opens_the_recovery_keys_own_dialog() {
    let engram = Engram::default();
    let mut rt = page(&engram, json!({"state": "needs_recovery_key"}));
    press(&mut rt, "button:setup-create-key");
    until(&mut rt, |rt| {
        matches!(
            &*rt.state.windows.first().dialog,
            Some(alfonso_desktop::dialog::Dialog::RecoveryChoice(_))
        )
    });
    assert_eq!(place(&rt), rules::TITLE);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    until(&mut rt, |rt| rt.state.windows.first().dialog.is_none());
    assert_boxes(&rt, &["backup-setup", "button:setup-create-key"]);
    assert!(sent(&engram).is_empty());
}
