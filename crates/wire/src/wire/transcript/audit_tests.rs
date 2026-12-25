use super::*;
use alfonso_chat::follow::moved_away;

#[test]
fn audit_reader_recovery_does_not_report_a_successful_stop_or_page() {
    let error = |body: &[u8]| CallError::Module(serde_json::from_slice(body).unwrap());
    let failed = stop_outcome(Err(error(fixture_bytes!(
        "phone-reader-recovery-v2/02-stop-status-unavailable.json"
    ))))
    .unwrap_err();
    assert_eq!(failed.reason, "this computer refused");
    assert!(!failed.maybe_sent);
    for (body, words) in [
        (
            fixture_bytes!("phone-reader-recovery-v2/05-page-plan-too-large.json").as_slice(),
            "Chat Views is busy right now. The app tries again.",
        ),
        (
            fixture_bytes!("phone-reader-recovery-v2/06-no-device-stamp.json").as_slice(),
            "Chat Views couldn’t give this chat.",
        ),
    ] {
        let error = error(body);
        assert_eq!(describe(&error, true), words);
        assert!(!moved_away(&refusal_of(&error)));
    }
}
