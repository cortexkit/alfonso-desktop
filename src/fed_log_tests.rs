use super::AccountLog;

#[test]
fn account_warning_reaches_the_app_log() {
    let lines = alfonso_core::log::capture(|| {
        tracing::subscriber::with_default(AccountLog, || {
            tracing::warn!(target: "alfonso_fed::runtime", status = 400, stage = "challenge",
                "Enrollment refused\r\nCheck the account");
        });
    });
    assert_eq!(
        lines.len(),
        1,
        "expected one account warning in the app log: {lines:?}"
    );
    assert!(lines[0].starts_with("alfonso: "), "{lines:?}");
    assert!(
        lines[0].ends_with(
            " account: Enrollment refused\\r\\nCheck the account status=400 stage=\"challenge\"\n"
        ),
        "{lines:?}"
    );
    assert_eq!(lines[0].lines().count(), 1, "{lines:?}");
}

#[test]
fn unrelated_targets_and_info_do_not_reach_the_app_log() {
    let lines = alfonso_core::log::capture(|| {
        tracing::subscriber::with_default(AccountLog, || {
            tracing::warn!(target: "rune::app", "unrelated warning");
            tracing::error!(target: "alfonso_fed_client::enrollment", "different crate");
            tracing::info!(target: "alfonso_fed::runtime", "below the log threshold");
            tracing::error!(target: "alfonso_fed", "account error");
        });
    });
    assert_eq!(
        lines.len(),
        1,
        "only the account error should be logged: {lines:?}"
    );
    assert!(lines[0].ends_with(" account: account error\n"), "{lines:?}");
}
