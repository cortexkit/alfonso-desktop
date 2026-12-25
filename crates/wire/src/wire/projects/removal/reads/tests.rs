use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::wire::{
    conn::fake::{Fake, Sent},
    projects::removal::{Target, preview},
};

fn paired() -> (Conn, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    let conn = Conn::Paired {
        fingerprint: "workshop".into(),
        name: None,
        link: fake.clone(),
    };
    (conn, fake)
}

/// The removal itself, as the registration-only review builds it.
fn removal() -> Request {
    let body = json!({"result": {
        "project": {"project_id": "one", "name": "Atlas"},
        "shared": false,
        "computers": [],
        "effects": [{"code": "registration_removed"}, {"code": "folders_kept"}],
        "plan_digest": "a6".repeat(32),
    }});
    let plan = preview(
        &Target::Project("one".into()),
        Ok(serde_json::to_vec(&body).unwrap()),
    )
    .unwrap();
    plan.removal("key").0
}

#[tokio::test]
async fn a_removal_can_never_be_sent_as_a_read() {
    for op in [
        Op::ProjectRemove,
        Op::WorkspaceRemove,
        Op::ProjectRemoveRoot,
    ] {
        assert!(!allowed(op), "{op:?}");
    }
    let request = removal();
    assert_eq!(request.op(), Op::ProjectRemove);
    let (conn, fake) = paired();
    let refused = read(&conn, &request).await.unwrap_err();
    assert!(matches!(&refused, CallError::NotSent(why)
        if why.is::<crate::wire::conn::Withheld>()));
    assert!(fake.sent.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_read_reaches_the_paired_computer_once_as_it_was_built() {
    let (conn, fake) = paired();
    let request = Request::new(Op::CoreProjectRemovalReview, json!({"project_id": "one"}));
    read(&conn, &request).await.unwrap();
    let sent = fake.sent.lock().unwrap();
    let [Sent::Call { module, body, .. }] = sent.as_slice() else {
        panic!("one call, got {sent:?}");
    };
    assert_eq!((*module, body), ("prefrontal", &request.body()));
}

/// What only this computer can say of itself never travels to another one.
#[tokio::test]
async fn this_computers_own_reads_never_go_over_a_paired_link() {
    let (conn, fake) = paired();
    for op in [Op::NodeSelf, Op::HubMembers] {
        assert!(read(&conn, &Request::new(op, json!({}))).await.is_err());
    }
    assert!(fake.sent.lock().unwrap().is_empty());
}
