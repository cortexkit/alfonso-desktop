use serde_json::{Value, json};

use super::*;
use crate::wire::consent::{self, Update};

/// Agent Coordination's recorded watch: no card, a filed card, then the card
/// gone after the module declined the job.
fn frames() -> Vec<Value> {
    let all: Value =
        serde_json::from_str(fixture!("awaited-work-approvals-v1.1/watch.json")).unwrap();
    all["frames"].as_array().unwrap().clone()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The filed row of the recorded watch, as Voice and Media's job.
fn row() -> Value {
    let mut row = frames()[1]["rows"][0].clone();
    row["job"]["module"] = json!("colliculus");
    row
}

fn frame(seq: u64, rows: Vec<Value>) -> Vec<u8> {
    bytes(&json!({"seq": seq, "rows": rows}))
}

/// Spending Tracker's recorded media card, as the row's card for `agent`.
fn approvals(card_id: &str, agent: &str) -> Approvals {
    let mut card: Value = serde_json::from_str(fixture!(
        "consent-requester-astrocyte-media-v1.2/default-ask-desktop-get-reply.json"
    ))
    .unwrap();
    let card = &mut card["result"];
    card["elicitationId"] = json!(card_id);
    card["scope"]["agent_id"] = json!(agent);
    let (cards, _, unreadable) =
        consent::page(&bytes(&json!({"result": {"records": [card]}}))).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    let mut approvals = Approvals::default();
    approvals.apply(Update::All(cards));
    approvals
}

fn chat() -> Key {
    ("opencode".into(), "main-a".into())
}

fn jobs(rows: Vec<Value>) -> Jobs {
    let mut stream = Stream::default();
    let (jobs, errors) = stream.frame(&frame(1, rows)).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    jobs
}

const NOW: i64 = 20_000;

#[test]
fn the_recorded_watch_reads_in_order_and_each_frame_replaces_the_list() {
    let mut stream = Stream::default();
    let lists: Vec<usize> = frames()
        .iter()
        .map(|one| {
            let (jobs, errors) = stream.frame(&bytes(one)).unwrap();
            assert!(errors.is_empty(), "{errors:?}");
            jobs.0.len()
        })
        .collect();
    assert_eq!(lists, [0, 1, 0]);
}

/// A frame out of order ends the opening; the app opens a new watch rather
/// than trusting a list that may have missed a change.
#[test]
fn a_frame_out_of_order_is_refused() {
    for seqs in [&[2][..], &[1, 1], &[1, 3]] {
        let mut stream = Stream::default();
        let last = seqs.len() - 1;
        for (at, seq) in seqs.iter().enumerate() {
            let read = stream.frame(&frame(*seq, vec![]));
            assert_eq!(read.is_err(), at == last, "{seqs:?}");
        }
    }
}

/// Two rows for one job, or one card for two jobs: neither is shown, and the
/// other rows stay.
#[test]
fn rows_that_disagree_about_a_job_or_a_card_are_left_out() {
    let mut other = row();
    other["job"]["key"] = json!("another-job");
    other["cardId"] = json!("el_other");
    let mut same_card = row();
    same_card["job"]["key"] = json!("third-job");
    let mut stream = Stream::default();
    let (jobs, errors) = stream
        .frame(&frame(1, vec![row(), other.clone(), same_card]))
        .unwrap();
    assert_eq!(errors, ["ambiguous waiting job or approval"]);
    assert_eq!(jobs.0.len(), 1);
    assert_eq!(jobs.0[0].job.key, "another-job");
    let mut broken = row();
    broken.as_object_mut().unwrap().remove("cardId");
    let (jobs, errors) = Stream::default()
        .frame(&frame(1, vec![broken, other]))
        .unwrap();
    assert_eq!(errors, ["unreadable waiting job at row 1"]);
    assert_eq!(jobs.0.len(), 1);
}

#[test]
fn a_head_media_job_links_only_its_own_pending_card_in_its_own_chat() {
    let cards = approvals("el_sample_spending_01", "agent-a");
    let shown = jobs(vec![row()]).media(None, "agent-a", &chat(), &cards, NOW);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].card, "el_sample_spending_01");
    assert_eq!(shown[0].task, "voice-media-job");
    assert_eq!(shown[0].model, "example-model");
    assert_eq!(shown[0].kind, "video");
    let none = |jobs: Jobs, agent: &str, chat: Key, cards: &Approvals, now: i64| {
        assert!(jobs.media(None, agent, &chat, cards, now).is_empty());
    };
    // Another Fonso, another chat, or no current chat.
    none(jobs(vec![row()]), "agent-b", chat(), &cards, NOW);
    none(
        jobs(vec![row()]),
        "agent-a",
        ("opencode".into(), "other".into()),
        &cards,
        NOW,
    );
    let mut no_chat = row();
    no_chat.as_object_mut().unwrap().remove("chat");
    none(jobs(vec![no_chat]), "agent-a", chat(), &cards, NOW);
    // A worker's job, or a job of another module.
    let mut worker = row();
    worker["from"] = json!({"kind": "worker", "taskId": "task-a"});
    none(jobs(vec![worker]), "agent-a", chat(), &cards, NOW);
    let mut other_module = row();
    other_module["job"]["module"] = json!("media-a");
    none(jobs(vec![other_module]), "agent-a", chat(), &cards, NOW);
    // A card that names another Fonso, has expired, or isn't listed.
    none(
        jobs(vec![row()]),
        "agent-a",
        chat(),
        &approvals("el_sample_spending_01", "agent-b"),
        NOW,
    );
    none(jobs(vec![row()]), "agent-a", chat(), &cards, 86_410_000);
    none(
        jobs(vec![row()]),
        "agent-a",
        chat(),
        &approvals("el_other", "agent-a"),
        NOW,
    );
    // Before this computer's approvals have been read, or after a failure.
    none(
        jobs(vec![row()]),
        "agent-a",
        chat(),
        &Approvals::default(),
        NOW,
    );
}

/// A paired computer's list names only that computer's cards: the same card
/// id held for this computer doesn't link from a paired watch.
#[test]
fn a_paired_watch_links_only_cards_held_for_that_computer() {
    let cards = approvals("el_sample_spending_01", "agent-a");
    assert!(
        jobs(vec![row()])
            .media(Some("paired-fingerprint"), "agent-a", &chat(), &cards, NOW)
            .is_empty()
    );
}
