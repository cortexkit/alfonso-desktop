//! Both service routes return a flow's connection beside a Fonso's own
//! permission. Neither row has a fleet target list. Replay the two replies
//! through the same pane; Desktop itself reads this computer's inventory.

use super::*;
use crate::wire::Op;
use serde_json::{Value, json};

fn wrapped(step: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": step["reply"]})).unwrap()
}

fn list(held: &mut Permissions, step: &Value) -> List {
    assert_eq!(step["method"], Op::PermissionsList.name());
    assert_eq!(step["params"], permissions::list_params(None));
    let response = permissions::list_outcome(Ok(wrapped(step))).unwrap();
    assert!(response.1.is_empty(), "skipped rows: {:?}", response.1);
    assert!(held.apply_read(Ok(response)));
    list_of(held, None)
}

#[test]
fn removing_the_flow_connection_leaves_the_fonsos_permission_alone() {
    let cases: Value =
        serde_json::from_str(fixture!("permissions-entry-row-v1/cases.json")).unwrap();
    for route in ["local-desktop", "paired-desktop"] {
        let [before, removal, after, repeated] =
            cases[route]["steps"].as_array().unwrap().as_slice()
        else {
            panic!("expected the four recorded steps for {route}");
        };
        let mut held = Permissions::default();
        let page = list(&mut held, before);
        assert_eq!(page.given.len(), 2);
        let flow = page
            .given
            .iter()
            .find(|group| group.name == "The automation daily-fetch, version 7")
            .unwrap();
        let [row] = flow.rows.as_slice() else {
            panic!("expected just the connection")
        };
        assert_eq!(
            row.subject,
            "Anthropic (API Key) key connected on this card"
        );
        assert_eq!(
            row.scope,
            "Use Anthropic (API Key) key connected on this card on api.anthropic.com/v1"
        );
        assert!(row.detail.contains("GET only"));
        assert!(row.shared.is_none());
        let grant = &row.revoke.as_ref().unwrap().grant;
        assert!(revocable(&held, grant));
        assert_eq!(
            picked(&held, None, Workers::default(), Some(row.index)).as_ref(),
            Some(grant)
        );
        assert_eq!(
            revoke_operation(grant).target,
            "claustrum/01MCC5RM000000000000000001"
        );
        assert_eq!(removal["method"], Op::PermissionsRevoke.name());
        assert_eq!(permissions::revoke_params(grant), removal["params"]);
        let ordinary = page
            .given
            .iter()
            .flat_map(|group| &group.rows)
            .find(|row| row.subject == "review-key")
            .unwrap();
        let neighbour = &ordinary.revoke.as_ref().unwrap().grant;
        assert_ne!(neighbour.id, grant.id);
        held.revoked(grant, Revoke::Sending, None);
        assert!(!revocable(&held, grant));
        assert!(revocable(&held, neighbour));
        let outcome = permissions::revoke_outcome(Ok(wrapped(removal)));
        assert_eq!(outcome, Revoke::Revoked);
        held.revoked(grant, outcome, None);
        assert!(!revocable(&held, grant));

        let page = list(&mut held, after);
        assert_eq!(page.given.len(), 1);
        let [left] = page.given[0].rows.as_slice() else {
            panic!("expected just the Fonso's grant")
        };
        assert_eq!(left.subject, "review-key");
        assert_eq!(&left.revoke.as_ref().unwrap().grant, neighbour);
        assert!(!revocable(&held, grant), "stale button after refresh");
        assert_eq!(
            sendable(&held),
            [revoke_operation(neighbour), revoke_operation(neighbour)]
        );
        // Read the recorded response to a repeated removal without sending
        // another request. The service asks for a different check once the row is gone.
        assert_eq!(repeated["params"], removal["params"]);
        assert_eq!(
            repeated["operator_confirm"]["operation"],
            "permissions.unblock"
        );
        assert_eq!(
            permissions::revoke_outcome(Ok(wrapped(repeated))),
            Revoke::AlreadyGone
        );
    }
}
