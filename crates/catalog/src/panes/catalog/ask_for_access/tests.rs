use super::*;
use crate::panes::connections::tools::shared::Shared;
use crate::wire::connections::decode_overview;

fn overview() -> Overview {
    decode_overview(include_bytes!(
        "../../../../../../fixtures/plugin-more-access-v1.1/overview-nothing-open.json"
    ))
    .unwrap()
}

#[test]
fn an_overview_already_out_cannot_overwrite_the_new_answer() {
    let mut overviews = Shared::default();
    let old = overviews.overview_sent();
    let overview = overview();
    let sign_in = SignIn::of(&overview.connections[0]);
    let mut changes = Changes::default();
    changes.sending(sign_in.clone());
    assert!(changes.settled(&sign_in, Ok(false), Some(old)));
    assert!(!changes.overview(old, &overview));
    assert!(!changes.get(&sign_in).unwrap().shown(true));
    assert!(changes.overview(overviews.overview_sent(), &overview));
    assert!(changes.get(&sign_in).is_none());
}

#[test]
fn a_refusal_leaves_the_read_preference_and_explains_why() {
    let overview = overview();
    let sign_in = SignIn::of(&overview.connections[0]);
    let mut changes = Changes::default();
    changes.sending(sign_in.clone());
    let reason = "This sign-in doesn't support requests for more access.";
    assert!(changes.settled(
        &sign_in,
        Err(SetError::Refused {
            code: "not_supported".into(),
            message: reason.into(),
        }),
        None
    ));
    assert!(!changes.overview(Stamp::default(), &overview));
    let change = changes.get(&sign_in).unwrap();
    assert!(change.shown(true));
    assert!(matches!(change, Change::Refused(words) if words == reason));
}
