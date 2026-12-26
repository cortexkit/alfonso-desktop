//! Which computers' lists are held for the sessions windows show. The rail
//! holds the lists it shows and lets them go when it is folded or shows
//! Fonsos; a session shown, or behind Back, needs its own computer's list
//! all the same, since that is what proves its row. It shares the list and
//! the watch that are held already, and asks for no second one.

use alfonso_core::panes::quick_sessions::{
    FolderSnapshot, ModelRead, ModelSnapshot, OpenDraftId, OpenPicks, OpenPlace, OpenSnapshots,
};
use alfonso_core::wire::head_model::{Choice, Choices};

use super::super::FONSOS;
use super::*;
use crate::source::quick_sessions::chats;
use crate::source::quick_sessions::chats::send::SEND;
use crate::source::quick_sessions::tests::key;

fn proved(rig: &Rig) -> bool {
    chats::proved(&rig.rt.state, &visit(&rig.rt).shown)
}

/// How many watches and list reads the computer was ever asked for.
fn asked(a: &Recorder) -> (usize, usize) {
    (a.script.watches(), a.script.lists())
}

#[test]
fn a_shown_session_keeps_its_computers_list_when_the_rail_lets_go() {
    let Chat { mut rig, a, .. } = opened(Runner::ModelRunner, Archive::ChatV1);
    // The rail held the whole list already: showing the session asked for
    // nothing more.
    assert_eq!(asked(&a), (1, 1));
    press_switch(&mut rig, FONSOS);
    rig.settle();
    assert_eq!(rig.consumers(), 0, "the rail let go of its lists");
    for open in [false, true] {
        rig.rt
            .update(|s, _| *s.windows.first_mut().rail_open = open);
        rig.settle();
        assert!(proved(&rig), "rail open {open}");
    }
    press_switch(&mut rig, SESSIONS);
    rig.settle();
    assert!(proved(&rig));
    assert_eq!(asked(&a), (1, 1), "a list was read again");
    assert_eq!(a.open_watches(), 1);

    // Behind Back it is held still, and once the area is left it goes.
    press_switch(&mut rig, FONSOS);
    rig.rt.update(crate::rail::quick_area::start);
    rig.settle();
    assert_eq!(a.open_watches(), 1, "behind the form");
    rig.rt.update(|s, tx| s.open_view("Fleet", tx));
    rig.until("the list let go", |_| a.open_watches() == 0);
    assert_eq!(asked(&a), (1, 1));
}

/// A list of one project's sessions comes and goes beside the list that
/// proves the session shown: the row stays proved, one watch serves both, and
/// the whole list is not read again.
#[test]
fn a_projects_list_beside_the_whole_one_leaves_a_shown_session_proved() {
    let Chat { mut rig, a, .. } = opened(Runner::ModelRunner, Archive::ChatV1);
    press_switch(&mut rig, FONSOS);
    rig.settle();
    assert_eq!(asked(&a), (1, 1));
    let held = std::rc::Rc::new(std::cell::Cell::new(None));
    for project in ["proj_example", "proj_other"] {
        let consumer = held.clone();
        rig.with_engine(move |engine| {
            consumer.set(Some(engine.acquire(&key(A), Some(project.into()))));
        });
        rig.settle();
        assert!(proved(&rig), "{project} listed too");
        let consumer = held.take().unwrap();
        rig.with_engine(move |engine| engine.release(consumer));
        rig.settle();
        assert!(proved(&rig), "{project} let go");
    }
    let whole = a.script.list_params();
    let whole = whole
        .iter()
        .filter(|params| !params["project_id"].is_string());
    assert_eq!(whole.count(), 1, "the whole list was read again");
    assert_eq!((a.script.watches(), a.open_watches()), (1, 1));
}

/// With no list held, showing a session takes one watch and one read of the
/// list, and nothing of the chat before that read names its row.
#[test]
fn a_session_shown_with_no_list_held_takes_one_of_its_own() {
    let (mut rig, a) = listed(Runner::ModelRunner);
    press_switch(&mut rig, FONSOS);
    rig.until("the rail's list let go", |_| a.open_watches() == 0);
    let before = asked(&a);
    a.take_captured();
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    rig.rt.update(|s, _| {
        assert!(area::open_chat(s, FIRST, &row_key(A, "qs_a")));
    });
    assert!(!proved(&rig), "proved by a list no longer held");
    let chat = shown(&rig).unwrap();
    rig.until("the row proved", proved);
    until_followed(&mut rig, &chat);
    rig.settle();
    assert_eq!(asked(&a), (before.0 + 1, before.1 + 1));
    assert_eq!((a.open_watches(), rig.consumers()), (1, 0));
    // The chat's own reads came after the list's.
    let order: Vec<String> = a
        .take_captured()
        .into_iter()
        .map(|got| serde_json::from_slice::<Value>(&got.body).unwrap())
        .map(|body| body["method"].as_str().unwrap().to_owned())
        .collect();
    let at = |method: &str| order.iter().position(|sent| sent == method);
    assert!(
        at("session.list") < at("session.chat_watch") && at("session.list").is_some(),
        "{order:?}"
    );
}

/// The computer goes from the account while a message's picture goes up:
/// nothing more of it goes, the list is let go of, and nothing watches a
/// computer that isn't there.
#[test]
fn a_computer_that_goes_takes_its_list_and_the_message_with_it() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV2);
    super::files::put_recorded_picture(&mut rig, &chat, Runner::ModelRunner);
    rig.frames(2);
    type_words(&mut rig.rt, &chat, "What's on this picture?");
    a.take_captured();
    for step in ["06-upload-begin", "07-upload-chunk", "08-upload-finish"] {
        a.script
            .queue_reply(Archive::ChatV2, &Runner::ModelRunner.sample(step));
    }
    settle_gate(&mut rig.rt);
    let pressed = chat.clone();
    rig.rt.update(move |s, tx| {
        let at = chats::at(s, FIRST, &pressed);
        assert!(chats::press_send(s, &at, SEND, tx));
    });
    rig.inventory(&[]);
    rig.until("the list let go", |_| a.open_watches() == 0);
    let watches = a.script.watches();
    rig.settle();
    let sent: Vec<String> = writes(&a).into_iter().map(|(method, ..)| method).collect();
    assert_eq!(sent, ["upload.begin"]);
    assert_eq!(a.script.watches(), watches);
    assert!(!proved(&rig));
    assert_eq!(
        box_words(&rig, &chat).as_deref(),
        Some("What's on this picture?")
    );
}

/// Sends a first message as the form does, and hands its engine the
/// receipt recorded of `runner`, which names the new session's row. Gives
/// that row.
pub(super) fn first_message(rig: &mut Rig, runner: Runner) -> Value {
    let mut row = row_of(runner.receipt(), A, "Studio", "qs_new");
    row["session"] = json!("a-new-session");
    row["open_request_key"] = json!("open-new");
    rig.want_personas(&[A], &[A]);
    rig.until("Studio's personas", |rig| {
        rig.host().engine().persona_choices(&key(A)).is_some()
    });
    let reply = serde_json::to_vec(&json!({"result": {"session": row}})).unwrap();
    let words = |field: &str| row[field].as_str().unwrap().to_owned();
    let model: alfonso_core::wire::head_model::Selection =
        serde_json::from_value(row["model"].clone()).unwrap();
    let (owner, runner, harness) = (key(A), words("runner"), words("harness"));
    let (project, folders) = (words("project_id"), vec![words("folder")]);
    let models = Choices {
        catalog_version: "example-catalog".into(),
        empty_reason: None,
        runner_module: runner.clone(),
        models: vec![Choice {
            provider: model.provider.clone(),
            model: model.model.clone(),
            variants: vec!["high".into()],
            default_variant: None,
            service_tiers: vec!["standard".into()],
            pin_only: false,
            billing: Default::default(),
        }],
    };
    let picks = OpenPicks {
        place: OpenPlace::Project {
            id: project.clone(),
            folder: Some(folders[0].clone()),
        },
        runner: runner.clone(),
        harness: harness.clone(),
        model: Some(model),
        persona: Some(words("persona")),
    };
    let request_key = words("open_request_key");
    rig.with_engine(move |engine| {
        let snapshots = || OpenSnapshots {
            models: ModelSnapshot {
                owner: &owner,
                runner: &runner,
                harness: &harness,
                revision: 1,
                read: ModelRead::Read(&models),
            },
            folders: FolderSnapshot {
                owner: &owner,
                project_id: &project,
                revision: 1,
                approved: &folders,
            },
        };
        let id = OpenDraftId::new(77);
        assert!(engine.create_open_draft(id, owner.clone(), "Hello".into()));
        engine.set_open_picks(id, picks);
        let press = engine.review_open(id, snapshots()).unwrap();
        let (ticket, _) = engine
            .press_open(id, &press, snapshots(), &request_key, "message-example")
            .unwrap();
        assert!(engine.open_reply(&ticket, Ok(&reply)));
    });
    row
}

/// A first message sent here opens its session. The receipt alone proves
/// nothing; the watch names the new row, the list the rail holds is read
/// again, and with that the reply shows and the next message can go, with
/// nothing pressed in between.
#[test]
fn a_new_sessions_reply_shows_and_the_next_message_goes_once_the_list_names_it() {
    let (mut rig, a) = listed(Runner::ModelRunner);
    let row = first_message(&mut rig, Runner::ModelRunner);
    let before = asked(&a);
    a.take_captured();
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    rig.rt.update(|s, _| {
        assert!(area::open_chat(s, FIRST, &row_key(A, "qs_new")));
    });
    rig.settle();
    assert!(!proved(&rig), "a receipt proved the row");
    assert_eq!(chat_requests(&a), Vec::<String>::new());

    a.script.add_row(row);
    a.notice(&json!({"version": 1, "changed": ["qs_new"]}));
    let chat = shown(&rig).unwrap();
    until_followed(&mut rig, &chat);
    assert_eq!(asked(&a).0, before.0, "a second watch");
    assert!(element(&rig.rt, crate::chat::quick::CHECK_AGAIN).is_none());
    a.take_captured();
    super::sends::next_id(&mut rig, "quick-second");
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-03-send");
    type_words(&mut rig.rt, &chat, "And the second shelf?");
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, SEND);
    until_accepted(&mut rig, &chat, "the next message accepted");
    assert_eq!(writes(&a).len(), 1);
}
