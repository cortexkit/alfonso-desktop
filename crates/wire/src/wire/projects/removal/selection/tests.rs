use super::*;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccc";
const PROJECT: &str = "pj-combined-owners";
const END: u64 = 1_802_592_000_000;

// Reuse the two services' recorded reply shapes on the same roster. A
// service's digest is opaque and can differ on every computer and opening.
fn reply(query: &Query) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let read = |file: &str| {
        serde_json::from_slice::<Value>(&std::fs::read(path.join(file)).unwrap()).unwrap()
    };
    let mut answer = match query.owner {
        Owner::ChatViews => panic!("a Chat Views read needs a chat selection"),
        Owner::MagicContext => read("mc-project-removal-v2/review-sharing-on.json"),
        Owner::AgentCoordination => {
            read("prefrontal-project-removal-v1.1/review.json")["reply"].take()
        }
    };
    let digit = match (query.computer(), query.owner) {
        (A, Owner::MagicContext) => "a",
        (A, Owner::AgentCoordination) => "c",
        (B, Owner::MagicContext) => "d",
        (B, Owner::AgentCoordination) => "e",
        (C, Owner::MagicContext) => "f",
        (C, Owner::AgentCoordination) => "0",
        _ => unreachable!(),
    };
    let r = &mut answer["result"];
    r["computer"] = json!(query.computer());
    r["review_digest"] = json!(digit.repeat(64));
    if query.owner == Owner::MagicContext {
        let group = &mut r["groups"][2];
        group["counts"]["answers"] = json!(1);
        group["shared_view"]["count"] = json!(1);
        group["shared_view"]["ids_digest"] = json!("0".repeat(64));
        group["label"] = json!("One shared answer");
        if query.computer() == B {
            for index in [0, 2] {
                r["groups"][index]["shared_view"]["synced_through"] = json!(99);
            }
        }
    }
    answer
}

fn complete(edit: impl Fn(&Query, &mut Value)) -> Selection {
    complete_for(PROJECT, edit)
}

fn complete_for(project: &str, edit: impl Fn(&Query, &mut Value)) -> Selection {
    let (mut reading, queries) = Reading::start(project, &[B.into(), A.into()]).unwrap();
    assert_eq!(queries.len(), 4);
    for query in queries.into_iter().rev() {
        let request = query.request();
        assert_eq!(request.params(), &json!({"project_id":project}));
        assert_eq!(request.op().name(), "project.removal_review");
        assert_eq!(request.op().far_module(), Some(module(query.owner)));
        let mut v = reply(&query);
        edit(&query, &mut v["result"]);
        reading
            .accept(query, &serde_json::to_vec(&v).unwrap())
            .unwrap();
    }
    reading.finish(END - 1).unwrap()
}

#[test]
fn an_unchecked_review_is_not_registration_alone() {
    let mut s = complete(|_, _| {});
    assert_eq!(s.reviews().len(), 4);
    assert_eq!(s.shared_with(), [A, B]);
    let none = s.preview(END - 1).unwrap();
    assert_eq!(none.op(), Op::ProjectRemovePreview);
    let entries = none.params()["owners"].as_array().unwrap();
    assert_eq!(entries.len(), 5);
    assert!(entries.iter().all(|e| e["selected"] == json!([])));
    for id in [
        GroupId::Notes,
        GroupId::AnswersShared,
        GroupId::MemoriesLocal,
        GroupId::MemoriesShared,
    ] {
        s.set(A, id, true).unwrap();
    }
    s.set(B, GroupId::QuickSessions, true).unwrap();
    assert!(!s.checked(A, GroupId::QuickSessions));
    s.set(B, GroupId::QuickSessions, false).unwrap();
    let preview = s.preview(END - 1).unwrap();
    assert_eq!(
        preview.params(),
        &json!({"project_id":PROJECT,"owners":[
            {"computer":A,"module":"magic-context","scope":"all_computers","review_digest":"a".repeat(64),"shared_with":[A,B],"selected":["memories_shared","answers_shared"]},
            {"computer":A,"module":"magic-context","scope":"this_computer","review_digest":"a".repeat(64),"selected":["memories_local","notes"]},
            {"computer":A,"module":"prefrontal","scope":"this_computer","review_digest":"c".repeat(64),"selected":[]},
            {"computer":B,"module":"magic-context","scope":"this_computer","review_digest":"d".repeat(64),"selected":[]},
            {"computer":B,"module":"prefrontal","scope":"this_computer","review_digest":"e".repeat(64),"selected":[]}
        ]})
    );
    assert_eq!(s.preview(END), Err(Problem::Expired));
}

#[test]
fn a_missing_or_crossed_reply_cannot_complete_a_different_review() {
    let (mut fresh, mut queries) = Reading::start(PROJECT, &[A.into()]).unwrap();
    for project in [PROJECT, "different"] {
        let (_, mut others) = Reading::start(project, &[A.into()]).unwrap();
        let old = others.pop().unwrap();
        let body = serde_json::to_vec(&reply(&old)).unwrap();
        assert_eq!(fresh.accept(old, &body), Err(Problem::DifferentOpening));
    }
    let q = queries.pop().unwrap();
    let bytes = serde_json::to_vec(&reply(&q)).unwrap();
    fresh.accept(q, &bytes).unwrap();
    assert_eq!(fresh.finish(END - 1).err(), Some(Problem::Incomplete));
    for roster in [vec![], vec![A.into(), A.into()], vec![A.to_uppercase()]] {
        assert_eq!(
            Reading::start(PROJECT, &roster).err(),
            Some(Problem::InvalidRoster)
        );
    }
}

#[test]
fn one_shared_copy_is_selectable_only_when_computers_agree_on_its_content() {
    let mut s = complete(|query, r| {
        if query.computer() == B && query.owner == Owner::MagicContext {
            r["groups"][0]["shared_view"]["ids_digest"] = json!("9".repeat(64));
        }
    });
    assert_eq!(
        s.set(A, GroupId::MemoriesShared, true),
        Err(Problem::DifferentSharedItems)
    );
    assert_eq!(
        s.set(B, GroupId::AnswersShared, true),
        Err(Problem::UnknownGroup)
    );
    s.set(A, GroupId::AnswersShared, true).unwrap();
    assert_eq!(
        s.preview(END - 1).unwrap().params()["owners"][0]["selected"],
        json!(["answers_shared"])
    );
}

#[test]
fn a_computer_with_sharing_off_keeps_only_local_choices() {
    let mut s = complete(|query, r| {
        if query.computer() == A && query.owner == Owner::MagicContext {
            r["sharing"] = json!("off");
            r["groups"]
                .as_array_mut()
                .unwrap()
                .retain(|g| g["scope"] == "this_computer");
            r["groups"][1]["counts"] = json!({"answers":0,"not_synced":2});
        }
    });
    assert_eq!(s.shared_with(), [B]);
    assert_eq!(s.set(A, GroupId::AnswersLocal, true), Err(Problem::NoItems));
    assert_eq!(
        s.set(A, GroupId::MemoriesShared, true),
        Err(Problem::UnknownGroup)
    );
    s.set(B, GroupId::MemoriesShared, true).unwrap();
    let preview = s.preview(END - 1).unwrap();
    let rows = &preview.params()["owners"];
    assert_eq!(rows[0]["scope"], "this_computer");
    assert_eq!(rows[2]["shared_with"], json!([B]));
    assert_eq!(rows[2]["selected"], json!(["memories_shared"]));
}

mod chats;
mod confirmation;
mod progress;
mod records;
