use super::*;
use crate::wire::connections::overview_reply;

const ON: &[u8] =
    include_bytes!("../../../../../../fixtures/plugin-more-access-v1.1/overview-nothing-open.json");
const OFF: &[u8] =
    include_bytes!("../../../../../../fixtures/plugin-more-access-v1.1/overview-switched-off.json");
const OPEN: &[u8] =
    include_bytes!("../../../../../../fixtures/plugin-more-access-v1.1/overview-open-request.json");
const HIDDEN: &[u8] =
    include_bytes!("../../../../../../fixtures/plugin-more-access-v1.1/overview-hidden-tool.json");
const SET: &[u8] =
    include_bytes!("../../../../../../fixtures/plugin-more-access-v1.1/ask-for-access-set.json");

#[test]
fn reads_recorded_preferences_and_open_requests() {
    for (record, on, scopes) in [
        (ON, true, None),
        (OFF, false, None),
        (OPEN, true, Some("workers:write")),
        (HIDDEN, true, Some("Triage Issues")),
    ] {
        let body: Value = serde_json::from_slice(record).unwrap();
        let live_body = serde_json::to_vec(&json!({"result": body})).unwrap();
        let overview = overview_reply(Ok(record.to_vec())).unwrap();
        assert_eq!(overview, overview_reply(Ok(live_body)).unwrap());
        let [row] = overview.connections.as_slice() else {
            panic!("expected one connection")
        };
        assert_eq!(row.ask_for_access, Some(on));
        assert_eq!(
            row.needs_access,
            scopes.map(|scope| Need {
                asked_at_ms: 1798045000000,
                card_id: "el_1".into(),
                scopes: vec![scope.into()],
            })
        );
    }
}

#[test]
fn unsupported_or_unreadable_preferences_leave_the_connection_intact() {
    for fields in [
        json!({}),
        json!({"ask_for_access": "false", "needs_access": {"card_id": 2}}),
    ] {
        let mut row = json!({"connection_id": "cloudflare", "state": "active"});
        row.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        let row: super::super::Connection = serde_json::from_value(row).unwrap();
        assert_eq!(row.ask_for_access, None);
        assert_eq!(row.needs_access, None);
    }
}

#[test]
fn setting_uses_the_recorded_request_and_only_accepts_confirmation_for_its_connection() {
    let id = "plugin-cortexkit__cloudflare";
    let recorded: Value = serde_json::from_slice(SET).unwrap();
    let (target, _, bytes) = set(id, false);
    assert!(matches!(
        target,
        subc_protocol::RouteTarget::ManagementSurface { .. }
    ));
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        recorded["request"]
    );
    let receive = |id, reply: Value| set_reply(id, Ok(serde_json::to_vec(&reply).unwrap()));
    assert_eq!(receive(id, recorded["reply"].clone()), Ok(false));
    assert_eq!(receive(id, json!({"result": recorded["reply"]})), Ok(false));
    assert_eq!(
        receive("another", recorded["reply"].clone()),
        Err(SetError::Unconfirmed)
    );
    assert_eq!(
        receive(id, json!({"connection_id": id})),
        Err(SetError::Unconfirmed)
    );
    assert_eq!(
        receive(
            id,
            json!({"result": {"error": {"code": "not_found", "message": "The sign-in was removed."}}})
        ),
        Err(SetError::Refused {
            code: "not_found".into(),
            message: "The sign-in was removed.".into()
        })
    );
}
