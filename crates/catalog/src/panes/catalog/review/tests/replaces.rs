//! The installer's recorded updates of Linear from its `/sse` address to
//! `/mcp`, with the version they replace pinned
//! (`fixtures/catalog-consumer-replaces-v1/`): the address and the sign-in
//! bound to it move together, which the review shows and can approve, and a
//! replaced package the installer couldn't read ends the review with the
//! words for a service that isn't available.

use super::lifetime::{absent, current, keys};
use super::*;
use crate::wire::projects::review::AccessChange;

const UPDATE: &str = "replaces-phone-update.json";
const UNAVAILABLE: &str = "replaces-phone-replaced-package-unavailable.json";

#[test]
fn an_address_moved_with_its_sign_in_can_be_approved_as_recorded() {
    for (name, case, apply) in [
        (
            UPDATE,
            "phone-prepare",
            Some(("phone-apply", "phone-update-replaces")),
        ),
        (
            UNAVAILABLE,
            "phone-replacement-prepare-before-refusal",
            None,
        ),
        (UNAVAILABLE, "phone-plain-prepare-after-refusal", None),
    ] {
        let reviewed = reviewed(name, case);
        assert_eq!(reviewed.assessment().blockers, [], "{case}");
        let card = reviewed.assessment().plugins().next().unwrap();
        assert_eq!(
            card.access,
            Some(PluginAccess::Changes(vec![AccessChange {
                label: "url".into(),
                before: "https://mcp.linear.app/sse".into(),
                after: "https://mcp.linear.app/mcp".into(),
                change: "changed".into(),
            }])),
            "{case}"
        );
        assert_eq!(applies(&reviewed), 1, "{case}");
        // The approval sends exactly the recorded apply.
        if let Some((applied, key)) = apply {
            let approval = reviewed.approval().unwrap();
            assert_eq!(body(&approval.request(key)), request(name, applied));
        }
    }
}

#[test]
fn a_replaced_package_that_cant_be_read_says_a_service_isnt_available() {
    let attempts = Attempts::default();
    let case = "phone-prepare-refused";
    let (mut dialog, asked) = Opened::open(opened(UNAVAILABLE, case), Noun::Plugin, &attempts);
    let mut keys = keys(&[]);
    let reply = review_reply(Op::CatalogReviewPrepare, result(UNAVAILABLE, case));
    assert_eq!(
        dialog.prepared(&here(), asked.unwrap().ticket, reply, &attempts, &mut keys),
        None
    );
    assert!(dialog.reviewed().is_none());
    let installed = absent();
    let view = dialog.view(&attempts, &current(&installed, 1));
    assert_eq!(
        view.point.unwrap(),
        Point {
            busy: false,
            label: "A required service isn\u{2019}t available.".into(),
            aside: None,
            act: Some(Act::TryAgain),
        }
    );
    assert!(!view.confirm.unwrap().enabled);
}
