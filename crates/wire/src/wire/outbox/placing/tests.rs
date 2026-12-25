//! Send again on a file Occipital refused to place in the chat's project
//! folder, checked with clocks the test moves and messages built as each
//! refusal leaves them.

use std::sync::Arc;

use super::super::{Choice, Outbox, SavedMessage, SendState, Sent, Standing, Upload, standing};
use super::Resume;
use crate::attachments::Staged;
use crate::wire::upload::{Placing, Prompt, Refusal, Refused, Started, Then};

/// When Occipital lets go of the refused upload in these tests.
const UNTIL: i64 = 1_800_000_000_000;
const WORDS: &str = "workshop can't write to this project's folder. Check the folder permissions and privacy settings on that computer, then send again.";

fn file(name: &str) -> Staged {
    Staged {
        name: name.into(),
        mime: "text/plain".into(),
        bytes: Arc::from(&b"notes"[..]),
    }
}

/// An upload begun for the folder, its bytes all sent, whose begin
/// promised the folder is read again at each placement until `until`.
fn begun(id: &str, until: Option<i64>, refused: Option<Refused>) -> Upload {
    Upload::Begun(Started {
        id: id.into(),
        chunk: 1024,
        prompt: None,
        checks_folder_until: until,
        refused,
    })
}

fn held(id: &str, until: Option<i64>, refused: Option<Refused>) -> Upload {
    Upload::Held {
        attachment: format!("{id}-attachment"),
        upload: id.into(),
        media_only: Some(false),
        checks_folder_until: until,
        refused,
    }
}

fn refused(call: Placing, then: Then) -> Option<Refused> {
    Some(Refused {
        refusal: Refusal::DestinationNotPermitted,
        call,
        then,
    })
}

/// A message to a paired computer's chat whose files stand as `uploads`,
/// not sent for `words`.
fn message(uploads: Vec<Upload>, words: &str) -> Sent {
    let mut sent = Sent::for_test("Here are the notes", SendState::NotSent(words.into()))
        .to_computer(Some("workshop-fingerprint"), None)
        .with_runner(Some("broca"));
    sent.files = (0..uploads.len())
        .map(|at| file(&format!("notes-{at}.txt")))
        .collect();
    sent.uploads = uploads;
    sent
}

/// One file headed for the folder, its finish refused.
fn finish_refused(until: Option<i64>) -> Sent {
    message(
        vec![begun(
            "up-1",
            until,
            refused(Placing::Finish, Then::Uploads),
        )],
        WORDS,
    )
}

fn shown_at(sent: &Sent, wall: i64) -> Standing {
    standing(
        sent,
        None,
        || Some("Abel"),
        || None,
        |_| "9:41".into(),
        (wall, || wall),
        crate::clock::Zone::Utc,
    )
}

fn choices(sent: &Sent, wall: i64) -> Vec<Choice> {
    shown_at(sent, wall).choices().collect()
}

fn key(sent: &Sent) -> (String, String) {
    (sent.harness.clone(), sent.session.clone())
}

#[test]
fn send_again_stands_beside_edit_and_delete_only_while_a_checked_upload_is_held() {
    let sent = finish_refused(Some(UNTIL));
    assert_eq!(
        sent.placement_offer(UNTIL - 1),
        Some(Resume {
            file: 0,
            upload: "up-1".into(),
            call: Placing::Finish,
            then: Then::Uploads,
            until: UNTIL,
        })
    );
    assert_eq!(
        choices(&sent, UNTIL - 1),
        [Choice::TryAgain, Choice::Edit, Choice::Delete]
    );
    // From the moment Occipital lets the upload go, only Edit and Delete.
    assert_eq!(sent.placement_offer(UNTIL), None);
    assert_eq!(choices(&sent, UNTIL), [Choice::Edit, Choice::Delete]);
    // An upload whose begin made no promise to check the folder again.
    let legacy = finish_refused(None);
    assert_eq!(legacy.placement_offer(0), None);
    assert_eq!(choices(&legacy, 0), [Choice::Edit, Choice::Delete]);
}

#[test]
fn a_placement_refusal_reads_exactly_as_made_and_any_other_reason_as_a_sentence() {
    // The computer's name keeps its lower case, with or without the offer.
    for sent in [finish_refused(Some(UNTIL)), finish_refused(None)] {
        assert_eq!(
            sent.placement_refusal(),
            Some(Refusal::DestinationNotPermitted)
        );
        assert_eq!(shown_at(&sent, 0).reason.as_deref(), Some(WORDS));
    }
    let mut changed = message(
        vec![begun(
            "up-1",
            Some(UNTIL),
            Some(Refused {
                refusal: Refusal::FolderChanged,
                call: Placing::Finish,
                then: Then::Uploads,
            }),
        )],
        super::super::FOLDER_CHANGED,
    );
    assert_eq!(
        shown_at(&changed, 0).reason.as_deref(),
        Some(super::super::FOLDER_CHANGED)
    );
    // A project that moved to another folder takes a new message.
    assert_eq!(changed.placement_offer(0), None);
    assert_eq!(choices(&changed, 0), [Choice::Edit, Choice::Delete]);
    // The same words with no typed refusal are an ordinary reason.
    changed.uploads = vec![begun("up-1", Some(UNTIL), None)];
    changed.state = SendState::NotSent(WORDS.into());
    assert_eq!(
        shown_at(&changed, 0).reason.as_deref(),
        Some(
            "Workshop can't write to this project's folder. Check the folder permissions and privacy settings on that computer, then send again."
        )
    );
    let ordinary = message(Vec::new(), "this computer refused the file notes.txt");
    assert_eq!(
        shown_at(&ordinary, 0).reason.as_deref(),
        Some("This computer refused the file notes.txt.")
    );
    assert_eq!(choices(&ordinary, 0), [Choice::Edit, Choice::Delete]);
}

/// A change to a message, which a test names.
type Change = Box<dyn Fn(&mut Sent)>;

#[test]
fn every_upload_the_message_reuses_must_be_held_with_the_same_promise() {
    let held_until = UNTIL - 5_000;
    // A file sent before, one held for the prompt, the refused one, and one
    // not started yet, which the message starts afresh once it is placed.
    let mixed = message(
        vec![
            Upload::Done("/path/to/project/notes-0.txt".into()),
            held("up-0", Some(held_until), None),
            begun("up-1", Some(UNTIL), refused(Placing::Finish, Then::Uploads)),
            Upload::NotDone,
        ],
        WORDS,
    );
    let offer = mixed.placement_offer(0).unwrap();
    assert_eq!((offer.file, offer.until), (2, held_until));
    assert_eq!(mixed.placement_offer(held_until), None);

    let near_misses: Vec<(&str, Change)> = vec![
        (
            "a held file with no promise",
            Box::new(|sent| sent.uploads[1] = held("up-0", None, None)),
        ),
        (
            "a file not started before the refused one",
            Box::new(|sent| sent.uploads[0] = Upload::NotDone),
        ),
        (
            "another upload part way",
            Box::new(|sent| sent.uploads[3] = begun("up-3", Some(UNTIL), None)),
        ),
        (
            "two refusals",
            Box::new(|sent| {
                sent.uploads[1] = held("up-0", Some(UNTIL), refused(Placing::Place, Then::Paths))
            }),
        ),
        (
            "a finish named for a file held for the prompt",
            Box::new(|sent| {
                sent.uploads[2] = Upload::Begun(Started {
                    id: "up-1".into(),
                    chunk: 1024,
                    prompt: Some(Prompt {
                        media_only: None,
                        fits: false,
                    }),
                    checks_folder_until: Some(UNTIL),
                    refused: refused(Placing::Finish, Then::Uploads),
                })
            }),
        ),
        (
            "a refused finish that goes on placing held files",
            Box::new(|sent| {
                sent.uploads[2] = begun("up-1", Some(UNTIL), refused(Placing::Finish, Then::Paths))
            }),
        ),
        (
            "an earlier try that may have arrived",
            Box::new(|sent| sent.uncertain = true),
        ),
        (
            "a file the uploads don't account for",
            Box::new(|sent| sent.files.push(file("late.txt"))),
        ),
        ("no session", Box::new(|sent| sent.session = String::new())),
    ];
    for (what, change) in near_misses {
        let mut sent = mixed.clone();
        change(&mut sent);
        assert_eq!(sent.placement_offer(0), None, "{what}");
        assert!(
            !choices(&sent, 0).contains(&Choice::TryAgain),
            "{what}: Send again was offered"
        );
    }

    // A try over for good goes again only as a new message, with its files
    // uploaded afresh, never by picking up the refused placement.
    let mut renewed = mixed.clone();
    renewed.renew = true;
    assert_eq!(renewed.placement_offer(0), None);
    assert_eq!(renewed.placement_refusal(), None);

    // Placing the held files after the runner needed paths: every one of
    // them is already uploaded, so none may still be missing.
    let paths = message(
        vec![
            held("up-0", Some(UNTIL), refused(Placing::Place, Then::Paths)),
            held("up-1", Some(UNTIL + 1), None),
        ],
        WORDS,
    );
    assert_eq!(paths.placement_offer(0).unwrap().then, Then::Paths);
    let mut missing = paths.clone();
    missing.uploads[1] = Upload::NotDone;
    assert_eq!(missing.placement_offer(0), None);
}

#[test]
fn a_press_goes_only_to_the_chat_and_runner_the_message_went_to_while_offered() {
    let sent = finish_refused(Some(UNTIL));
    let at = (Some("workshop-fingerprint"), Some(7));
    let mut outbox = Outbox {
        sent: vec![sent.clone()],
        editing: Vec::new(),
    };
    let elsewhere = ("broca".to_string(), "ses_other".to_string());
    for (what, computer, chat, runner, wall) in [
        (
            "another computer",
            Some("shed"),
            key(&sent),
            Some("broca"),
            0,
        ),
        ("this computer", None, key(&sent), Some("broca"), 0),
        ("another session", at.0, elsewhere, Some("broca"), 0),
        ("another runner", at.0, key(&sent), Some("codex"), 0),
        ("an unknown runner", at.0, key(&sent), None, 0),
        (
            "after the upload expired",
            at.0,
            key(&sent),
            Some("broca"),
            UNTIL,
        ),
    ] {
        assert_eq!(
            outbox.resume_placement(&sent.id, (computer, at.1), &chat, runner, wall),
            None,
            "{what}"
        );
        assert_eq!(outbox.sent[0], sent, "{what} changed the message");
    }
    let id = outbox.resume_placement(&sent.id, at, &key(&sent), Some("broca"), UNTIL - 1);
    assert_eq!(id.as_deref(), Some(sent.id.as_str()));
    let going = &outbox.sent[0];
    assert_eq!(going.state, SendState::Sending);
    assert_eq!(going.binding, Some(7));
    assert!(going.resuming_placement() && going.resume_holds(UNTIL - 1));
    assert!(!going.resume_holds(UNTIL));
    // On its way, it is offered no second press.
    assert_eq!(going.placement_offer(0), None);
    assert_eq!(
        outbox.resume_placement(&sent.id, at, &key(&sent), Some("broca"), 0),
        None
    );

    // With no link when it was handed on, it is taken back as it was: it
    // neither waits nor goes again by itself.
    outbox.unreached(&sent.id, "there is no link to CortexKit".into());
    let back = &outbox.sent[0];
    assert_eq!(back.state, SendState::NotSent(WORDS.into()));
    assert!(!back.resuming_placement() && !back.resends());
    assert!(back.placement_offer(0).is_some());
    assert_eq!(outbox.due_retries_at(1_000., 0).due, Vec::<String>::new());
}

#[test]
fn a_press_made_while_the_alfonso_moves_never_joins_the_move() {
    let sent = finish_refused(Some(UNTIL));
    let mut mover = Sent::for_test("moving", SendState::Sending);
    mover.agent = sent.agent.clone();
    mover.id = "client-2".into();
    let mut outbox = Outbox {
        sent: vec![sent.clone()],
        editing: Vec::new(),
    };
    outbox
        .resume_placement(
            &sent.id,
            (Some("workshop-fingerprint"), Some(7)),
            &key(&sent),
            Some("broca"),
            0,
        )
        .unwrap();
    outbox.enqueue(mover);
    outbox.sent[1].state = SendState::DeferredByMove;
    outbox.sent[1].movement = Some(super::super::moving::Wait::default());
    assert!(outbox.has_move_queue(&sent.agent));
    assert!(outbox.ready(&sent.id), "the press was not taken back");
    assert_eq!(outbox.sent[0].state, SendState::NotSent(WORDS.into()));
    assert!(!outbox.sent[0].resuming_placement());
}

#[test]
fn any_other_try_lets_the_refusal_go_and_resumes_as_before() {
    let mut outbox = Outbox {
        sent: vec![finish_refused(None)],
        editing: Vec::new(),
    };
    let id = outbox.sent[0].id.clone();
    assert_eq!(outbox.retry(&id), Some(id.clone()));
    assert_eq!(outbox.sent[0].uploads, [begun("up-1", None, None)]);
    assert!(!outbox.sent[0].resuming_placement());
}

#[test]
fn the_chat_wakes_when_the_soonest_offer_ends() {
    let mut outbox = Outbox {
        sent: vec![finish_refused(Some(UNTIL)), finish_refused(None)],
        editing: Vec::new(),
    };
    let mut later = finish_refused(Some(UNTIL + 60_000));
    later.id = "client-3".into();
    outbox.sent.push(later);
    assert_eq!(outbox.placement_deadline(0), Some(UNTIL));
    assert_eq!(outbox.placement_deadline(UNTIL), Some(UNTIL + 60_000));
    assert_eq!(outbox.placement_deadline(UNTIL + 60_000), None);
}

#[test]
fn the_offer_comes_back_from_the_drafts_file_and_old_drafts_offer_none() {
    let mut outbox = Outbox {
        sent: vec![finish_refused(Some(UNTIL))],
        editing: Vec::new(),
    };
    let saved = serde_json::to_string(&outbox.kept()).unwrap();
    let kept: std::collections::BTreeMap<String, Vec<SavedMessage>> =
        serde_json::from_str(&saved).unwrap();
    let mut reopened = Outbox::default();
    reopened.restore_kept("a", &kept["a"], "closed");
    let back = &reopened.sent[0];
    assert_eq!(back.uploads, outbox.sent[0].uploads);
    assert_eq!(back.placement_offer(0).unwrap().upload, "up-1");
    assert_eq!(back.placement_offer(0).unwrap().call, Placing::Finish);
    assert_eq!(
        choices(back, 0),
        [Choice::TryAgain, Choice::Edit, Choice::Delete]
    );

    // A drafts file from before the promise was kept reads as it did.
    let old = serde_json::json!([{
        "id": "client-1",
        "chat": ["opencode", "ses_a"],
        "computer": "workshop-fingerprint",
        "runner": "broca",
        "text": "Here are the notes",
        "files": [{"name": "notes-0.txt", "mime": "text/plain", "bytes": "bm90ZXM="}],
        "uploads": [{"Begun": {"id": "up-1", "chunk": 1024, "prompt": null}}],
        "at": 0,
        "state": {"not_sent": WORDS},
    }]);
    let old: Vec<SavedMessage> = serde_json::from_value(old).unwrap();
    let mut reopened = Outbox::default();
    reopened.restore_kept("a", &old, "closed");
    assert_eq!(reopened.sent[0].placement_offer(0), None);
    assert_eq!(
        choices(&reopened.sent[0], 0),
        [Choice::Edit, Choice::Delete]
    );

    // A press on its way when the app closed may have arrived.
    let id = outbox.sent[0].id.clone();
    let sent = outbox.sent[0].clone();
    outbox
        .resume_placement(
            &id,
            (Some("workshop-fingerprint"), None),
            &key(&sent),
            Some("broca"),
            0,
        )
        .unwrap();
    let saved = outbox.kept();
    let mut reopened = Outbox::default();
    reopened.restore_kept("a", &saved["a"], "closed");
    assert!(matches!(reopened.sent[0].state, SendState::Unknown(_)));
    assert_eq!(reopened.sent[0].placement_offer(0), None);
    assert!(!reopened.sent[0].resuming_placement());
}
