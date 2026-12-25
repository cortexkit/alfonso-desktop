use super::*;

const UNSTABLE: &[u8] = fixture_bytes!("phone-reader-claim-retry-v2/02-claim-unstable.json");
#[test]
fn unstable_sample_is_a_claim_error_not_a_bad_verdict() {
    let ClaimReply::Refused(error) = claim_answer(UNSTABLE).unwrap() else {
        panic!("the reader reported instability, not a verdict");
    };
    assert_eq!(error.code, "observation_unstable");
    assert_eq!(
        error.message,
        "session changed during both observation attempts; retry the claim"
    );
    assert!(!error.terminal);
}
