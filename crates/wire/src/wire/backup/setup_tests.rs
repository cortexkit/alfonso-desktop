//! Every recorded reply of turning on backup, from engram's tags
//! `engram-backup-enable-v1` and `engram-backup-join-v1`: what each one means
//! to the app, how the member `setup` reads when it is odd, and what the
//! three operations carry.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::setup::{
    ComputerState, First, Invitation, Offer, PairedComputer, Reason, Setup, Start, State,
};
use super::*;
use crate::gate::Operation;

type Meaning = Option<(State, Option<Reason>, Option<&'static str>)>;

fn enable_samples() -> Value {
    let all: Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/engram-backup-enable-v1/replies.json"
    ))
    .unwrap();
    assert_eq!(all["contract"], "engram-backup-enable-v1");
    all["replies"].clone()
}

fn join_samples() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/engram-backup-join-v1/app.json"
    ))
    .unwrap()
}

/// The recorded reply `name` as a call hands it over.
fn replied(samples: &Value, name: &str) -> Result<Vec<u8>, CallError> {
    let record = &samples[name];
    assert!(record.is_object(), "no sample {name}");
    let reply = &record["reply"];
    match record["frame"].as_str().unwrap() {
        "response" | "stream_data" => Ok(serde_json::to_vec(reply).unwrap()),
        "error" => Err(CallError::Module(subc_protocol::ErrorBody {
            code: reply["code"].as_str().unwrap().into(),
            message: reply["message"].as_str().unwrap().into(),
            detail: reply.get("detail").cloned(),
        })),
        frame => panic!("{name}: an unknown frame {frame}"),
    }
}

/// The setup the recorded reply `name` brings, and the code when it is a
/// refusal, read as the app reads that method's reply.
fn read(samples: &Value, name: &str) -> (Option<String>, Option<Setup>) {
    let method = samples[name]["method"].as_str().unwrap();
    let reply = replied(samples, name);
    if method.starts_with("backup.overview") {
        let overview: Overview = answer(reply, name).unwrap();
        return (None, overview.setup);
    }
    match setup_answer(reply) {
        Ok(setup) => (None, Some(setup)),
        Err(failure) => (
            Some(
                failure
                    .code()
                    .expect("a recorded refusal has a code")
                    .into(),
            ),
            refused_setup(&failure),
        ),
    }
}

fn check(samples: &Value, meanings: &[(&str, Option<&str>, Meaning)]) {
    let ops = [
        Op::BackupOverview,
        Op::BackupOverviewWatch,
        Op::BackupEnable,
        Op::BackupJoin,
        Op::BackupEnableCancel,
    ];
    for (name, record) in samples.as_object().unwrap() {
        assert!(
            ops.iter()
                .any(|op| op.name() == record["method"].as_str().unwrap()),
            "{name}: a method the app doesn't have"
        );
        assert!(
            meanings.iter().any(|(listed, ..)| listed == name),
            "{name}: a sample nothing is said about"
        );
    }
    assert_eq!(samples.as_object().unwrap().len(), meanings.len());
    for &(name, code, meaning) in meanings {
        let (refused, setup) = read(samples, name);
        assert_eq!(refused.as_deref(), code, "{name}");
        let read = setup
            .as_ref()
            .map(|setup| (setup.state, setup.reason, setup.request_key.as_deref()));
        assert_eq!(read, meaning, "{name}");
    }
}

#[test]
fn backup_setup_every_recorded_reply_of_turning_on_reads_as_it_means() {
    let samples = enable_samples();
    check(
        &samples,
        &[
            (
                "cancel_idle",
                None,
                Some((State::Off, Some(Reason::Cancelled), Some("example-setup"))),
            ),
            ("cancel_invalid_request", Some("invalid_request"), None),
            (
                "cancel_other_key",
                None,
                Some((State::WaitingForPerson, None, Some("example-setup"))),
            ),
            (
                "cancel_too_late",
                Some("too_late"),
                Some((State::SettingUp, None, Some("not-cancellable"))),
            ),
            ("cancel_untrusted", Some("operator_carrier_required"), None),
            (
                "cancel_valid",
                None,
                Some((State::Off, Some(Reason::Cancelled), Some("example-setup"))),
            ),
            ("enable_already_on", None, Some((State::On, None, None))),
            (
                "enable_already_running",
                Some("already_running"),
                Some((State::SettingUp, None, Some("example-setup"))),
            ),
            ("enable_busy", Some("busy"), None),
            ("enable_invalid_limit", Some("invalid_request"), None),
            ("enable_local_only", Some("local_only_enrollment"), None),
            ("enable_module_forbidden", Some("caller_forbidden"), None),
            ("enable_no_identity", Some("internal"), None),
            ("enable_no_storage", Some("no_storage"), None),
            (
                "enable_reused_key_different_limit",
                Some("invalid_request"),
                None,
            ),
            (
                "enable_setting_up",
                None,
                Some((State::SettingUp, None, Some("example-setup"))),
            ),
            ("enable_untrusted", Some("operator_carrier_required"), None),
            (
                "enable_waiting_for_person",
                None,
                Some((State::WaitingForPerson, None, Some("example-setup"))),
            ),
            (
                "failed_account_not_active",
                None,
                Some((
                    State::Failed,
                    Some(Reason::AccountNotActive),
                    Some("example-setup"),
                )),
            ),
            (
                "failed_cloud_proxy_refused",
                None,
                Some((
                    State::Failed,
                    Some(Reason::CloudProxyRefused),
                    Some("example-setup"),
                )),
            ),
            (
                "failed_cloud_proxy_sign_in",
                None,
                Some((
                    State::Failed,
                    Some(Reason::CloudProxySignIn),
                    Some("example-setup"),
                )),
            ),
            (
                "failed_cloud_proxy_unreachable",
                None,
                Some((
                    State::Failed,
                    Some(Reason::CloudProxyUnreachable),
                    Some("example-setup"),
                )),
            ),
            (
                "failed_cloud_unavailable",
                None,
                Some((
                    State::Failed,
                    Some(Reason::CloudUnavailable),
                    Some("example-setup"),
                )),
            ),
            (
                "failed_internal",
                None,
                Some((State::Failed, Some(Reason::Internal), Some("example-setup"))),
            ),
            (
                "failed_old_backup_cleanup",
                None,
                Some((
                    State::Failed,
                    Some(Reason::OldBackupCleanup),
                    Some("example-setup"),
                )),
            ),
            (
                "failed_update_required",
                None,
                Some((
                    State::Failed,
                    Some(Reason::UpdateRequired),
                    Some("example-setup"),
                )),
            ),
            (
                "failed_vault_unavailable",
                None,
                Some((
                    State::Failed,
                    Some(Reason::VaultUnavailable),
                    Some("example-setup"),
                )),
            ),
            (
                "needs_account",
                None,
                Some((State::NeedsAccount, None, Some("example-setup"))),
            ),
            (
                "needs_approval",
                None,
                Some((State::NeedsApproval, None, Some("example-setup"))),
            ),
            (
                "needs_approval_unknown",
                None,
                Some((State::NeedsApproval, None, Some("example-setup"))),
            ),
            (
                "needs_credit",
                None,
                Some((State::NeedsCredit, None, Some("example-setup"))),
            ),
            (
                "needs_recovery_key",
                None,
                Some((State::NeedsRecoveryKey, None, Some("example-setup"))),
            ),
            (
                "off_cancelled",
                None,
                Some((State::Off, Some(Reason::Cancelled), Some("example-setup"))),
            ),
            (
                "off_declined",
                None,
                Some((State::Off, Some(Reason::Declined), Some("example-setup"))),
            ),
            (
                "off_interrupted",
                None,
                Some((State::Off, Some(Reason::Interrupted), Some("example-setup"))),
            ),
            (
                "off_nobody_can_confirm",
                None,
                Some((
                    State::Off,
                    Some(Reason::NobodyCanConfirm),
                    Some("example-setup"),
                )),
            ),
            (
                "off_timed_out",
                None,
                Some((State::Off, Some(Reason::TimedOut), Some("example-setup"))),
            ),
            ("overview_off", None, Some((State::Off, None, None))),
            ("overview_checking", None, Some((State::Off, None, None))),
            (
                "overview_offer",
                None,
                Some((State::Off, None, Some("price-check"))),
            ),
            ("overview_on", None, Some((State::On, None, None))),
            (
                "watch_needs_recovery_key",
                None,
                Some((State::NeedsRecoveryKey, None, Some("watch-setup"))),
            ),
            ("watch_off", None, Some((State::Off, None, None))),
            (
                "watch_setting_up",
                None,
                Some((State::SettingUp, None, Some("watch-setup"))),
            ),
        ],
    );
    let setup = |name| read(&samples, name).1.unwrap();
    const LIMIT: Option<u64> = Some(50_000_000_000);
    assert_eq!(setup("enable_setting_up").quota_bytes, LIMIT);
    assert_eq!(setup("overview_off"), Setup::default());
    assert_eq!(
        setup("enable_waiting_for_person"),
        Setup {
            state: State::WaitingForPerson,
            request_key: Some("example-setup".into()),
            quota_bytes: LIMIT,
            confirm_by_ms: Some(1_797_930_290_000),
            ..Setup::default()
        }
    );
    // The first backup's own confirmation asks no other computer, and which
    // computers have the backups isn't known: that is not an empty list.
    assert_eq!(
        setup("needs_approval").first_computer,
        Some(First {
            name: Some("Study computer".into()),
            fingerprint: None,
            since_ms: Some(1_797_930_000_000),
        })
    );
    assert_eq!(setup("needs_approval").computers, None);
    assert_eq!(setup("needs_approval_unknown").first_computer, None);
    // The amounts are decimal strings on the wire.
    assert_eq!(
        setup("overview_offer").offer,
        Some(Offer {
            currency: "USD".into(),
            storage_per_gb_month_nanos: 15_000_000,
            credit_nanos: None,
        })
    );
    // The rest of an overview is read beside its setup.
    let on: Overview = answer(replied(&samples, "overview_on"), "overview").unwrap();
    assert_eq!(
        (super::State::Behind, Some(1_797_930_000_000), None),
        (on.state, on.next_backup_at, on.last_backup_at)
    );
}

#[test]
fn backup_setup_every_recorded_reply_of_joining_reads_as_it_means() {
    let samples = join_samples();
    check(
        &samples,
        &[
            (
                "cancel_after_attempt_ended",
                None,
                Some((
                    State::NeedsApproval,
                    Some(Reason::Cancelled),
                    Some("request"),
                )),
            ),
            (
                "cancel_different_attempt",
                None,
                Some((State::WaitingForPerson, None, Some("request"))),
            ),
            ("cancel_on", None, Some((State::On, None, None))),
            (
                "cancel_too_late",
                Some("too_late"),
                Some((State::SettingUp, None, Some("approved-request"))),
            ),
            (
                "cancel_while_other_computer_is_away",
                None,
                Some((
                    State::NeedsApproval,
                    Some(Reason::Cancelled),
                    Some("request"),
                )),
            ),
            ("join_already_on", None, Some((State::On, None, None))),
            (
                "join_another_attempt",
                None,
                Some((State::SettingUp, None, Some("approved-request"))),
            ),
            (
                "join_different_attempt",
                Some("already_running"),
                Some((State::WaitingForPerson, None, Some("request"))),
            ),
            ("join_invalid", Some("invalid_request"), None),
            ("join_key_reused", Some("request_key_reused"), None),
            ("join_local_only", Some("local_only_enrollment"), None),
            (
                "join_no_computer_ready",
                Some("computer_away"),
                Some((State::NeedsApproval, None, None)),
            ),
            ("join_no_identity", Some("internal"), None),
            ("join_no_storage", Some("no_storage"), None),
            (
                "join_not_ready",
                Some("not_ready"),
                Some((State::NeedsAccount, None, None)),
            ),
            (
                "join_replay_after_cancel",
                None,
                Some((
                    State::NeedsApproval,
                    Some(Reason::Cancelled),
                    Some("request"),
                )),
            ),
            (
                "join_replay_waiting",
                None,
                Some((State::WaitingForPerson, None, Some("request"))),
            ),
            (
                "join_started",
                None,
                Some((State::SettingUp, None, Some("request"))),
            ),
            ("join_untrusted", Some("operator_carrier_required"), None),
            (
                "overview_cancelled",
                None,
                Some((
                    State::NeedsApproval,
                    Some(Reason::Cancelled),
                    Some("approved-request"),
                )),
            ),
            (
                "overview_cloud_unavailable",
                None,
                Some((
                    State::NeedsApproval,
                    Some(Reason::CloudUnavailable),
                    Some("approved-request"),
                )),
            ),
            (
                "overview_computers",
                None,
                Some((State::NeedsApproval, None, None)),
            ),
            (
                "overview_declined",
                None,
                Some((
                    State::NeedsApproval,
                    Some(Reason::Declined),
                    Some("approved-request"),
                )),
            ),
            (
                "overview_internal",
                None,
                Some((
                    State::NeedsApproval,
                    Some(Reason::Internal),
                    Some("approved-request"),
                )),
            ),
            (
                "overview_interrupted",
                None,
                Some((
                    State::NeedsApproval,
                    Some(Reason::Interrupted),
                    Some("approved-request"),
                )),
            ),
            (
                "overview_not_paired",
                None,
                Some((
                    State::NeedsApproval,
                    Some(Reason::NotPaired),
                    Some("approved-request"),
                )),
            ),
            ("overview_on", None, Some((State::On, None, None))),
            (
                "overview_setting_up_away",
                None,
                Some((
                    State::SettingUp,
                    Some(Reason::ComputerAway),
                    Some("request"),
                )),
            ),
            (
                "overview_timed_out",
                None,
                Some((
                    State::NeedsApproval,
                    Some(Reason::TimedOut),
                    Some("approved-request"),
                )),
            ),
            (
                "overview_setting_up_cloud_proxy_refused",
                None,
                Some((
                    State::SettingUp,
                    Some(Reason::CloudProxyRefused),
                    Some("approved-request"),
                )),
            ),
            (
                "overview_setting_up_cloud_proxy_sign_in",
                None,
                Some((
                    State::SettingUp,
                    Some(Reason::CloudProxySignIn),
                    Some("approved-request"),
                )),
            ),
            (
                "overview_setting_up_cloud_proxy_unreachable",
                None,
                Some((
                    State::SettingUp,
                    Some(Reason::CloudProxyUnreachable),
                    Some("approved-request"),
                )),
            ),
            (
                "overview_setting_up_vault_unavailable",
                None,
                Some((
                    State::SettingUp,
                    Some(Reason::VaultUnavailable),
                    Some("approved-request"),
                )),
            ),
            (
                "overview_update_required",
                None,
                Some((
                    State::NeedsApproval,
                    Some(Reason::UpdateRequired),
                    Some("approved-request"),
                )),
            ),
            (
                "overview_vault_unavailable",
                None,
                Some((
                    State::NeedsApproval,
                    Some(Reason::VaultUnavailable),
                    Some("approved-request"),
                )),
            ),
            (
                "overview_waiting",
                None,
                Some((State::WaitingForPerson, None, Some("request"))),
            ),
        ],
    );
    let setup = |name| read(&samples, name).1.unwrap();
    let row = |id: &str, name: &str, state, last_seen_ms| PairedComputer {
        id: id.repeat(32),
        name: Some(name.into()),
        state,
        last_seen_ms,
    };
    assert_eq!(
        setup("overview_computers").computers,
        Some(vec![
            row("1", "Home Desk", ComputerState::Ready, None),
            row(
                "3",
                "Work Desk",
                ComputerState::Away,
                Some(1_790_000_000_000)
            ),
            row("4", "Study", ComputerState::Unavailable, None),
        ])
    );
    for name in [
        "overview_waiting",
        "join_replay_waiting",
        "join_different_attempt",
    ] {
        let setup = setup(name);
        assert_eq!(setup.waiting_for.as_deref(), Some("Home Desk"), "{name}");
        assert_eq!(setup.confirm_by_ms, Some(1_790_086_400_000), "{name}");
        assert_eq!(setup.computers, None, "{name}");
    }
}

/// Every recorded reply of a computer that was in the backup and fell out of
/// it, from engram's `way-back.json` files.
#[test]
fn backup_setup_every_recorded_reply_of_the_way_back_reads_as_it_means() {
    let read_file = |bytes: &[u8]| -> Value { serde_json::from_slice(bytes).unwrap() };
    let join = read_file(include_bytes!(
        "../../../../../fixtures/engram-backup-join-v1/way-back.json"
    ));
    check(
        &join,
        &[
            (
                "cancel_keys_lost",
                None,
                Some((State::KeysLost, Some(Reason::Cancelled), Some("request"))),
            ),
            (
                "join_keys_lost",
                None,
                Some((State::SettingUp, None, Some("request"))),
            ),
            (
                "join_removed",
                None,
                Some((State::SettingUp, None, Some("request"))),
            ),
            (
                "overview_keys_lost",
                None,
                Some((State::KeysLost, None, None)),
            ),
            (
                "overview_keys_lost_alone",
                None,
                Some((State::KeysLost, None, None)),
            ),
            ("overview_removed", None, Some((State::Removed, None, None))),
            (
                "overview_removed_backup_waits",
                None,
                Some((State::Removed, None, None)),
            ),
            (
                "overview_removed_cancelled",
                None,
                Some((State::Removed, Some(Reason::Cancelled), Some("request"))),
            ),
            (
                "overview_removed_cloud_unavailable",
                None,
                Some((
                    State::Removed,
                    Some(Reason::CloudUnavailable),
                    Some("request"),
                )),
            ),
            (
                "overview_removed_computer_away",
                None,
                Some((
                    State::SettingUp,
                    Some(Reason::ComputerAway),
                    Some("request"),
                )),
            ),
            (
                "overview_removed_computers",
                None,
                Some((State::Removed, None, None)),
            ),
            (
                "overview_removed_computers_disagree",
                None,
                Some((
                    State::Removed,
                    Some(Reason::ComputersDisagree),
                    Some("request"),
                )),
            ),
            (
                "overview_removed_declined",
                None,
                Some((State::Removed, Some(Reason::Declined), Some("request"))),
            ),
            (
                "overview_removed_internal",
                None,
                Some((State::Removed, Some(Reason::Internal), Some("request"))),
            ),
            (
                "overview_removed_interrupted",
                None,
                Some((State::Removed, Some(Reason::Interrupted), Some("request"))),
            ),
            (
                "overview_removed_no_computer",
                None,
                Some((State::Removed, None, None)),
            ),
            (
                "overview_removed_not_paired",
                None,
                Some((State::Removed, Some(Reason::NotPaired), Some("request"))),
            ),
            (
                "overview_removed_timed_out",
                None,
                Some((State::Removed, Some(Reason::TimedOut), Some("request"))),
            ),
            (
                "overview_removed_update_required",
                None,
                Some((
                    State::Removed,
                    Some(Reason::UpdateRequired),
                    Some("request"),
                )),
            ),
            (
                "overview_removed_vault_refused",
                None,
                Some((
                    State::Removed,
                    Some(Reason::VaultUnavailable),
                    Some("request"),
                )),
            ),
            (
                "overview_removed_vault_unavailable",
                None,
                Some((
                    State::SettingUp,
                    Some(Reason::VaultUnavailable),
                    Some("request"),
                )),
            ),
            (
                "overview_removed_waiting",
                None,
                Some((State::WaitingForPerson, None, Some("request"))),
            ),
            (
                "overview_replacing",
                None,
                Some((State::SettingUp, Some(Reason::VaultUnavailable), None)),
            ),
        ],
    );
    let setup = |name| read(&join, name).1.unwrap();
    // The list is missing until the computers have answered, and after each
    // attempt that ended. That is not an empty one.
    assert_eq!(setup("overview_removed").computers, None);
    assert_eq!(setup("overview_removed_computers_disagree").computers, None);
    assert_eq!(
        setup("overview_removed_no_computer").computers,
        Some(Vec::new())
    );
    for name in ["overview_removed_computers", "overview_keys_lost"] {
        let states: Vec<_> = setup(name)
            .computers
            .unwrap()
            .iter()
            .map(|computer| computer.state)
            .collect();
        assert_eq!(
            states,
            [
                ComputerState::Ready,
                ComputerState::Away,
                ComputerState::Unavailable
            ],
            "{name}"
        );
        assert!(!setup(name).alone, "{name}");
    }
    let alone = setup("overview_keys_lost_alone");
    assert!(alone.alone && alone.computers.is_none());
    let waiting = setup("overview_removed_waiting");
    assert_eq!(waiting.waiting_for.as_deref(), Some("Home Desk"));
    assert_eq!(waiting.confirm_by_ms, Some(1_790_086_400_000));

    let enable = read_file(include_bytes!(
        "../../../../../fixtures/engram-backup-enable-v1/way-back.json"
    ));
    assert_eq!(enable["contract"], "engram-backup-enable-v1");
    check(
        &enable["replies"],
        &[
            (
                "enable_keys_lost",
                None,
                Some((State::KeysLost, None, None)),
            ),
            ("enable_removed", None, Some((State::Removed, None, None))),
            ("enable_replacing", Some("busy"), None),
        ],
    );
}

/// What two computers say to each other is no operation of the app's.
#[test]
fn backup_setup_the_app_has_none_of_the_computers_own_operations() {
    for file in [
        &include_bytes!("../../../../../fixtures/engram-backup-join-v1/peers.json")[..],
        include_bytes!("../../../../../fixtures/engram-backup-join-v1/changed-keys.json"),
    ] {
        let peers: Value = serde_json::from_slice(file).unwrap();
        let methods: Vec<_> = peers
            .as_object()
            .unwrap()
            .values()
            .map(|record| record["method"].as_str().unwrap().to_owned())
            .collect();
        assert!(!methods.is_empty());
        for op in [Op::BackupEnable, Op::BackupJoin, Op::BackupEnableCancel] {
            assert!(!methods.iter().any(|method| method == op.name()));
        }
    }
}

#[test]
fn backup_setup_a_missing_list_is_not_an_empty_one_and_a_bad_row_is_left_out() {
    let computers = |member: Value| setup(member).unwrap().computers;
    assert_eq!(computers(json!({"state": "needs_approval"})), None);
    assert_eq!(
        computers(json!({"state": "needs_approval", "computers": []})),
        Some(Vec::new())
    );
    let rows = computers(json!({"state": "needs_approval", "computers": [
        {"id": "one", "state": "ready"},
        {"id": "two", "state": "asleep"},
        {"name": "No id", "state": "ready"},
    ]}))
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].id.as_str(), rows[0].name.as_deref()),
        ("one", None)
    );
}

#[test]
fn backup_setup_unknown_words_and_unreadable_prices_keep_the_rest() {
    let read = setup(json!({
        "state": "resting",
        "reason": "full_moon",
        "requestKey": "key",
        "quotaBytes": 10_000_000_000u64,
        "offer": {"currency": "USD", "storagePerGbMonthNanos": "a lot"},
    }))
    .unwrap();
    assert_eq!(
        read,
        Setup {
            state: State::Unknown,
            reason: Some(Reason::Unknown),
            request_key: Some("key".into()),
            quota_bytes: Some(10_000_000_000),
            ..Setup::default()
        }
    );
    let credit = setup(json!({"state": "off", "offer": {
        "currency": "USD", "storagePerGbMonthNanos": "15000000", "creditNanos": "5000000000",
    }}));
    assert_eq!(
        credit.unwrap().offer.unwrap().credit_nanos,
        Some(5_000_000_000)
    );
    // Another computer is asked even when nothing names it.
    let unnamed = setup(json!({"state": "waiting_for_person", "waitingFor": {}})).unwrap();
    assert_eq!(unnamed.waiting_for.as_deref(), Some(""));
    assert_eq!(unnamed.waiting_for_id, None);
    let told = setup(json!({
        "state": "waiting_for_person",
        "waitingFor": {"name": "Studio", "fingerprint": "28dd3344abcdef000000000000000000"},
        "firstComputer": {"name": "Studio", "fingerprint": "66be3652000000000000000000000000"},
    }))
    .unwrap();
    assert_eq!(
        told.waiting_for_id.as_deref(),
        Some("28dd3344abcdef000000000000000000")
    );
    assert_eq!(
        told.first_computer.unwrap().fingerprint.as_deref(),
        Some("66be3652000000000000000000000000")
    );
}

#[test]
fn backup_setup_says_which_backups_still_wait_on_the_computer() {
    let samples: Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/engram-backup-join-v1/way-back.json"
    ))
    .unwrap();
    let (_, recorded) = read(&samples, "overview_removed_backup_waits");
    let recorded = recorded.unwrap();
    assert_eq!(recorded.state, State::Removed);
    assert_eq!(
        recorded.waiting_backups,
        Some(WaitingBackups {
            count: 1,
            newest_at_ms: Some(1_790_000_000_000),
        })
    );
    let base = samples["overview_removed_backup_waits"]["reply"]["result"]["setup"].clone();
    let waiting = |member: Value| {
        let mut value = base.clone();
        value["waitingBackups"] = member;
        let read = setup(value).unwrap();
        assert_eq!(read.state, State::Removed);
        read.waiting_backups
    };
    assert_eq!(
        waiting(json!({"count": 3, "newestAtMs": 1_800_000_000_000_i64})),
        Some(WaitingBackups {
            count: 3,
            newest_at_ms: Some(1_800_000_000_000),
        })
    );
    assert_eq!(
        waiting(json!({"count": 1})),
        Some(WaitingBackups {
            count: 1,
            newest_at_ms: None,
        })
    );
    // One this app can't read leaves the rest of the setup.
    assert_eq!(waiting(json!({"count": "some"})), None);
    assert_eq!(
        setup(json!({"state": "keys_lost"}))
            .unwrap()
            .waiting_backups,
        None
    );
}

#[test]
fn backup_setup_a_malformed_one_offers_nothing_and_leaves_the_overview_readable() {
    let overview = |setup: Value| -> Overview {
        let bytes = serde_json::to_vec(&json!({"state": "up_to_date", "setup": setup})).unwrap();
        body(&bytes, "overview").unwrap()
    };
    for broken in [
        json!("off"),
        json!({"state": 1}),
        json!({"state": "off", "quotaBytes": "50"}),
    ] {
        assert!(setup(broken.clone()).is_err());
        let overview = overview(broken);
        assert_eq!(overview.state, super::State::UpToDate);
        assert_eq!(overview.setup.unwrap().state, State::Unknown);
    }
    let bytes = serde_json::to_vec(&json!({"result": {"setup": {"state": 1}}})).unwrap();
    assert_eq!(setup_answer(Ok(bytes)), Err(Failure::Unreadable));
    // An engram that can't turn on backup sends no setup at all.
    let without: Overview = body(br#"{"state": "off"}"#, "overview").unwrap();
    assert_eq!(without.setup, None);
}

#[test]
fn backup_setup_each_operation_carries_its_key_and_names_its_computer_at_the_gate() {
    let on = Start::TurnOn {
        quota_bytes: 25_000_000_000,
    };
    assert_eq!(
        setup_start(on.clone(), "key"),
        (
            Op::BackupEnable,
            json!({"requestKey": "key", "quotaBytes": 25_000_000_000u64})
        )
    );
    let join = Start::Join {
        computer: "1".repeat(32),
    };
    assert_eq!(
        setup_start(join.clone(), "key"),
        (
            Op::BackupJoin,
            json!({"requestKey": "key", "computer": "1".repeat(32)})
        )
    );
    assert_eq!(
        setup_cancel(Some("key")),
        (Op::BackupEnableCancel, json!({"requestKey": "key"}))
    );
    assert_eq!(setup_cancel(None), (Op::BackupEnableCancel, json!({})));
    let operation = |kind, target: &str, choice: &str| Operation {
        kind,
        target: target.into(),
        choice: choice.into(),
    };
    assert_eq!(
        setup_start_operation(on, THIS_COMPUTER),
        operation("engram.backup_enable", "this computer", "25000000000")
    );
    assert_eq!(
        setup_start_operation(join, "far"),
        operation("engram.backup_join", "far", &"1".repeat(32))
    );
    assert_eq!(
        setup_cancel_operation("far"),
        operation("engram.backup_enable_cancel", "far", "")
    );
}

/// Both come with the engram after the one the recordings are from.
#[test]
fn backup_setup_reads_an_old_backup_that_is_still_being_removed() {
    let read = |value| super::setup::setup(value).unwrap();
    let removed = read(json!({
        "cleanupUntilMs": 1_798_100_000_000_i64, "quotaBytes": 50_000_000_000_u64,
        "reason": "old_backup_cleanup", "requestKey": "example-setup", "state": "failed",
    }));
    assert_eq!(removed.reason, Some(Reason::OldBackupCleanup));
    assert_eq!(removed.cleanup_until_ms, Some(1_798_100_000_000));
    let waits = read(json!({"reason": "vault_unavailable", "state": "setting_up"}));
    let said = (waits.state, waits.reason, waits.cleanup_until_ms);
    assert_eq!(
        said,
        (State::SettingUp, Some(Reason::VaultUnavailable), None)
    );
}

/// engram sends `checking` only beside "off", and leaves it out once the
/// account has answered.
#[test]
fn checking_is_read_only_where_it_is_said() {
    let samples = enable_samples();
    let setup = |name| read(&samples, name).1.unwrap();
    assert!(setup("overview_checking").checking);
    assert!(!setup("overview_off").checking);
    let read = |value| super::setup::setup(value).unwrap().checking;
    assert!(read(json!({"state": "off", "checking": true})));
    assert!(!read(json!({"state": "off", "checking": false})));
    assert!(!read(json!({"state": "off"})));
}

/// The other computer takes no request for a while: this one waits by
/// itself, says until when, and can be called off.
#[test]
fn backup_setup_waits_when_it_asked_too_often() {
    let samples: Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/engram-backup-join-v1/asked-too-often.json"
    ))
    .unwrap();
    check(
        &samples,
        &[
            (
                "cancel_asked_too_often",
                None,
                Some((State::Removed, Some(Reason::Cancelled), Some("request"))),
            ),
            (
                "overview_asked_too_often",
                None,
                Some((
                    State::SettingUp,
                    Some(Reason::AskedTooOften),
                    Some("request"),
                )),
            ),
        ],
    );
    let waits = read(&samples, "overview_asked_too_often").1.unwrap();
    assert_eq!(waits.retry_at_ms, Some(1_790_003_600_000));
}

fn copied_samples() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/engram-backup-join-v1/copied.json"
    ))
    .unwrap()
}

/// Every recorded reply of a computer that shares its backup entry with a
/// copied one, from engram's `copied.json` (`engram-backup-join-v1.3`).
#[test]
fn backup_setup_every_recorded_reply_of_a_copied_computer_reads_as_it_means() {
    let samples = copied_samples();
    check(
        &samples,
        &[
            (
                "cancel_copied",
                None,
                Some((State::Copied, Some(Reason::Cancelled), Some("request"))),
            ),
            (
                "join_copied",
                None,
                Some((State::SettingUp, None, Some("request"))),
            ),
            (
                "join_copied_other_key",
                Some("already_running"),
                Some((State::WaitingForPerson, None, Some("request"))),
            ),
            (
                "join_copied_twice",
                None,
                Some((State::WaitingForPerson, None, Some("request"))),
            ),
            ("overview_copied", None, Some((State::Copied, None, None))),
            (
                "overview_copied_cancelled",
                None,
                Some((State::Copied, Some(Reason::Cancelled), Some("request"))),
            ),
            (
                "overview_copied_declined",
                None,
                Some((State::Copied, Some(Reason::Declined), Some("request"))),
            ),
            (
                "overview_copied_internal",
                None,
                Some((State::Copied, Some(Reason::Internal), Some("request"))),
            ),
            (
                "overview_copied_interrupted",
                None,
                Some((State::Copied, Some(Reason::Interrupted), Some("request"))),
            ),
            (
                "overview_copied_nobody_can_confirm",
                None,
                Some((
                    State::Copied,
                    Some(Reason::NobodyCanConfirm),
                    Some("request"),
                )),
            ),
            (
                "overview_copied_question",
                None,
                Some((State::WaitingForPerson, None, Some("request"))),
            ),
            (
                "overview_copied_timed_out",
                None,
                Some((State::Copied, Some(Reason::TimedOut), Some("request"))),
            ),
        ],
    );
    let setup = |name| read(&samples, name).1.unwrap();
    // The question is asked on this computer alone: no other computer, no
    // phone, and no deadline to count down to.
    for name in [
        "overview_copied_question",
        "join_copied_twice",
        "join_copied_other_key",
    ] {
        let question = setup(name);
        assert!(question.only_here, "{name}");
        assert_eq!(question.waiting_for, None, "{name}");
        assert_eq!(question.confirm_by_ms, None, "{name}");
    }
    for name in [
        "overview_copied",
        "overview_copied_declined",
        "overview_copied_timed_out",
        "overview_copied_cancelled",
        "overview_copied_interrupted",
        "overview_copied_nobody_can_confirm",
        "overview_copied_internal",
    ] {
        assert!(!setup(name).only_here, "{name}");
    }

    let sentence = "Another computer is backing up as this one. This happens after moving to a new computer or restoring a copy of the disk.";
    let bytes = serde_json::to_vec(&samples["overview_copied"]["reply"]).unwrap();
    let overview: Overview = body(&bytes, "overview").unwrap();
    assert_eq!(overview.state, super::State::Failing);
    assert_eq!(
        overview.code.as_deref(),
        Some("publish_cloud_equivocation_detected")
    );
    assert_eq!(overview.sentence.as_deref(), Some(sentence));
    assert_eq!(overview.setup.as_ref().unwrap().state, State::Copied);

    // A watch event carries the overview bare, without the `result` envelope.
    let bare = samples["overview_copied"]["reply"]["result"].clone();
    let watched: Overview = body(&serde_json::to_vec(&bare).unwrap(), "overview").unwrap();
    assert_eq!(watched, overview);
}

/// The person deleted the account that this computer backed up to. Until they
/// say yes to a new setup, the overview says so beside what they can do.
#[test]
fn backup_setup_starts_again_where_the_account_was_deleted() {
    let enable: Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/engram-backup-enable-v1/account-gone.json"
    ))
    .unwrap();
    let enable = &enable["replies"];
    check(
        enable,
        &[
            (
                "enable",
                None,
                Some((State::SettingUp, None, Some("example-setup"))),
            ),
            ("overview_checking", None, Some((State::Off, None, None))),
            (
                "overview_cloud_unavailable",
                None,
                Some((
                    State::Failed,
                    Some(Reason::CloudUnavailable),
                    Some("example-setup"),
                )),
            ),
            (
                "overview_declined",
                None,
                Some((State::Off, Some(Reason::Declined), Some("example-setup"))),
            ),
            (
                "overview_interrupted_after_yes",
                None,
                Some((State::Off, Some(Reason::Interrupted), Some("example-setup"))),
            ),
            (
                "overview_needs_account",
                None,
                Some((State::NeedsAccount, None, None)),
            ),
            (
                "overview_needs_approval",
                None,
                Some((State::NeedsApproval, None, None)),
            ),
            (
                "overview_needs_credit",
                None,
                Some((State::NeedsCredit, None, None)),
            ),
            (
                "overview_needs_recovery_key",
                None,
                Some((State::NeedsRecoveryKey, None, None)),
            ),
            ("overview_off", None, Some((State::Off, None, None))),
            (
                "overview_old_backup_cleanup",
                None,
                Some((State::Failed, Some(Reason::OldBackupCleanup), None)),
            ),
            (
                "overview_setting_up",
                None,
                Some((State::SettingUp, None, Some("example-setup"))),
            ),
            (
                "overview_setting_up_after_yes",
                None,
                Some((State::SettingUp, None, Some("example-setup"))),
            ),
            (
                "overview_waiting_for_person",
                None,
                Some((State::WaitingForPerson, None, Some("example-setup"))),
            ),
        ],
    );
    let join: Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/engram-backup-join-v1/account-gone.json"
    ))
    .unwrap();
    check(
        &join,
        &[
            (
                "join",
                None,
                Some((State::SettingUp, None, Some("request"))),
            ),
            (
                "overview_computers",
                None,
                Some((State::NeedsApproval, None, None)),
            ),
            (
                "overview_declined",
                None,
                Some((
                    State::NeedsApproval,
                    Some(Reason::Declined),
                    Some("request"),
                )),
            ),
            (
                "overview_vault_unavailable",
                None,
                Some((
                    State::SettingUp,
                    Some(Reason::VaultUnavailable),
                    Some("request"),
                )),
            ),
            (
                "overview_waiting",
                None,
                Some((State::WaitingForPerson, None, Some("request"))),
            ),
        ],
    );

    let overview =
        |samples: &Value, name| -> Overview { answer(replied(samples, name), name).unwrap() };
    let gone = overview(enable, "overview_off");
    assert_eq!(gone.state, super::State::Failing);
    assert_eq!(gone.code.as_deref(), Some("account_gone"));
    assert!(
        gone.sentence
            .unwrap()
            .contains("Turn on backup to start again.")
    );
    let agreed = overview(enable, "overview_setting_up_after_yes");
    assert_eq!((agreed.state, agreed.code), (super::State::Unknown, None));
    assert_eq!(
        overview(&join, "overview_waiting").state,
        super::State::Unknown
    );
}

/// Giving a computer of its own to a copied computer calls `backup_join`
/// with only the request key, and authorises exactly that at the gate.
#[test]
fn backup_setup_own_backup_join_carries_no_computer() {
    assert_eq!(
        setup_start(Start::Own, "key"),
        (Op::BackupJoin, json!({"requestKey": "key"}))
    );
    assert_eq!(
        setup_start_operation(Start::Own, THIS_COMPUTER),
        Operation {
            kind: Op::BackupJoin.name(),
            target: THIS_COMPUTER.into(),
            choice: String::new(),
        }
    );
}

#[test]
fn backup_setup_only_a_clear_answer_of_the_account_is_an_invitation() {
    let all: Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/engram-backup-invitation-v1-pretag/invitation.json"
    ))
    .unwrap();
    let samples = &all["replies"];
    let known = [
        ("backup_exists", Invitation::Unknown, State::NeedsApproval),
        ("invited", Invitation::Invited, State::Off),
        ("malformed", Invitation::Unknown, State::Off),
        ("missing_refusal", Invitation::Unknown, State::Off),
        ("not_invited", Invitation::NotInvited, State::Off),
        ("old_unknown", Invitation::Unknown, State::Off),
        ("out_of_credit", Invitation::Invited, State::NeedsCredit),
        ("pending", Invitation::Unknown, State::Off),
        ("post_not_invited", Invitation::Unknown, State::Failed),
        ("unavailable", Invitation::Unknown, State::Off),
        ("watch_invited", Invitation::Invited, State::Off),
        ("watch_unknown", Invitation::Unknown, State::Off),
    ];
    assert_eq!(samples.as_object().unwrap().len(), known.len());
    for (name, invitation, state) in known {
        let (_, setup) = read(samples, name);
        let setup = setup.unwrap();
        assert_eq!(
            (setup.invitation, setup.state),
            (invitation, state),
            "{name}"
        );
        assert_eq!(setup.checking, name == "pending", "{name}");
        let refused = (name == "post_not_invited").then_some(Reason::NotInvited);
        assert_eq!(setup.reason, refused, "{name}");
    }
    // A word this app doesn't know, or none, is no invitation.
    for value in [json!("maybe"), json!(true), Value::Null] {
        let read = super::setup::setup(json!({"state": "off", "invitation": value})).unwrap();
        assert_eq!(read.invitation, Invitation::Unknown);
    }
}
