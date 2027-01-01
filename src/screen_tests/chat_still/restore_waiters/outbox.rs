use std::path::Path;
use std::sync::Arc;

use alfonso_chat::list::{sample::Sample, shared::View};
use alfonso_core::attachments::stage;
use alfonso_core::wire::outbox::{SendState, new_sent};
use alfonso_core::wire::quick_chat::QuickChatKey;
use serde_json::{Value, json};

use crate::chat::{chat_ref::ChatRef, composer::chat_words_key, items::Does, subject::Subject};
use crate::screen_tests::{click, physical_return, rect_of, top_of};
use crate::source::quick_sessions::{
    area, chats,
    recorders::{Archive, Kind, Recorder, personas_reply, row},
    tests::{A, Rig, row_key},
};
use crate::state::FIRST;

const ID: &str = "outgoing-from-desktop";
const PHOTO: &str = "Returned map.png";
const CAPTION: &str = "Map from another device";
const REMOTE_ID: &str = "outgoing-from-phone";
const SEND: &str = "session.enqueue_user_message";

fn opening(remote: bool) -> Value {
    let mut page = json!({
        "log":"quick-chat-outbox", "asOf": 2, "stretches": [{}], "entries": [{
            "id":"chat", "kind":"chat", "simple":true, "rev":1, "place":"~",
            "content":{"sender":{"takeBack":true}, "activity":{"state":"idle"}}
        }]
    });
    if remote {
        page["entries"].as_array_mut().unwrap().push(json!({
            "id": REMOTE_ID, "kind": "person", "state": "unknown", "simple": true,
            "rev": 2, "place": "~001797940800000", "content": {
                "text": CAPTION,
                "parts": [{"type": "text", "text": CAPTION}, {
                    "type": "file", "filename": "phone.png", "mime": "image/png"
                }]
            }
        }));
    }
    page
}

fn session(config: Option<&Path>, remote: bool) -> (Rig, Arc<Recorder>, QuickChatKey) {
    session_with(config, opening(remote), |_| {})
}

fn session_with(
    config: Option<&Path>,
    opening: Value,
    configure: impl FnOnce(&Recorder),
) -> (Rig, Arc<Recorder>, QuickChatKey) {
    let mut rig = Rig::with_saved_drafts((1280., 920.), config);
    rig.rt.update(|s, _| {
        crate::screen_tests::paired_reads::live_sample_fleet(s);
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 4,
            ready: 4,
        };
    });
    let recorder = rig.pair("fa", A);
    recorder.script.set_rows(vec![row(A, "Studio", "qs_a")]);
    configure(&recorder);
    rig.show_sessions(1, true);
    rig.until("the session listed", |rig| rig.rows(1, A) == ["qs_a"]);
    rig.ready_paired(A, &recorder);
    let log = opening["log"].as_str().unwrap().to_owned();
    recorder
        .script
        .queue_made_watch("session.chat_watch", vec![opening]);
    recorder
        .script
        .queue_reply(Archive::ChatV2, "model-runner-02-details");
    rig.rt
        .update(|s, _| assert!(area::open_chat(s, FIRST, &row_key(A, "qs_a"))));
    let chat = area::visit(&rig.rt.state, FIRST)
        .unwrap()
        .shown
        .chat
        .clone();
    let listed = chat.listed();
    rig.until("the session's standing and write route", |rig| {
        let s = &rig.rt.state;
        chats::writes_in(s, FIRST, &chat)
            && s.data.held_chat_list(&listed).is_some_and(|follow| {
                follow
                    .held()
                    .resume(View::Full)
                    .is_some_and(|(held, _)| held == log)
            })
    });
    (rig, recorder, chat)
}

fn picture() -> alfonso_core::attachments::Staged {
    stage(PHOTO, crate::chat::scenes::map_png(32, 24, 0)).unwrap()
}

fn seed(
    rig: &mut Rig,
    chat: &QuickChatKey,
    state: SendState,
    files: Vec<alfonso_core::attachments::Staged>,
) {
    rig.rt.update(move |s, _| {
        let mut sent = new_sent(
            Subject::quick(chat).key(),
            &chat.listed(),
            "Words from the outgoing row".into(),
            files,
            s.clock.now(),
            false,
            None,
        );
        sent.id = ID.into();
        sent.state = state;
        s.data.quick_sessions.chats.sent.sent.push(sent);
    });
}

fn click_status(rig: &mut Rig, key: &str) {
    rig.until(key, |rig| rect_of(&rig.rt, key).is_some());
    settle_gate(rig);
    let hit = rect_of(&rig.rt, key).unwrap();
    click(&mut rig.rt, hit);
}

fn settle_gate(rig: &mut Rig) {
    rig.rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
    });
}

fn status_controls(rig: &Rig, id: &str) -> Vec<String> {
    rig.rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "button")
        .filter_map(|e| e.key)
        .filter(|key| key.starts_with("sent-") && key.ends_with(id))
        .collect()
}

fn changes(recorder: &Recorder, method: &str) -> Vec<Value> {
    recorder
        .take_captured()
        .into_iter()
        .filter(|request| matches!(request.kind, Kind::Change(_)))
        .map(|request| serde_json::from_slice::<Value>(&request.body).unwrap())
        .filter(|request| request["method"] == method)
        .map(|request| request["params"].clone())
        .collect()
}

#[test]
fn quick_outbox_buttons_support_every_shared_action_except_program_management() {
    let expected = |does| match does {
        Does::InstallProgram | Does::ProgramSettings => false,
        Does::TryAgain
        | Does::SendNow
        | Does::CallDoctor
        | Does::ChooseModel
        | Does::Edit
        | Does::Delete
        | Does::Discard
        | Does::EditWaiting
        | Does::DeleteWaiting => true,
    };
    for does in [
        Does::TryAgain,
        Does::SendNow,
        Does::CallDoctor,
        Does::ChooseModel,
        Does::Edit,
        Does::Delete,
        Does::Discard,
        Does::EditWaiting,
        Does::DeleteWaiting,
        Does::InstallProgram,
        Does::ProgramSettings,
    ] {
        assert_eq!(chats::sent::supports(does), expected(does), "{does:?}");
    }
}

#[test]
fn quick_outbox_edit_keeps_new_words_and_brings_back_the_picture() {
    let (mut rig, recorder, chat) = session(None, false);
    rig.rt.update(|s, _| {
        chats::field(s, FIRST, &chat, None).insert("New words already here");
        chats::keep(s, FIRST, &chat);
    });
    let photo = picture();
    seed(
        &mut rig,
        &chat,
        SendState::NotSent("not accepted".into()),
        vec![photo.clone()],
    );
    click_status(&mut rig, &format!("sent-edit-{ID}"));
    rig.until("the words and picture in the box", |rig| {
        let Some(draft) = rig.host().chats.draft(1, &chat) else {
            return false;
        };
        draft.words.after.text == "New words already here\nWords from the outgoing row"
            && draft.files.staged == [photo.clone()]
            && rig.host().chats.sent.get(ID).is_none()
    });
    assert!(!recorder.received_change("session.chat_take_back"));
    assert!(!recorder.received_change(SEND));
}

#[test]
fn quick_outbox_call_doctor_opens_in_the_window_showing_the_session() {
    let (mut rig, recorder, chat) = session(None, false);
    seed(&mut rig, &chat, SendState::HostRefused(None), Vec::new());
    let button = format!("sent-{}-{ID}", Does::CallDoctor.key());
    click_status(&mut rig, &button);
    rig.until("Doctor in the quick session’s window", |rig| {
        matches!(
            *rig.rt.state.windows.first().dialog,
            Some(crate::dialog::Dialog::Doctor(_))
        )
    });
    assert!(!recorder.received_change(SEND));
}

#[test]
fn quick_outbox_choose_model_opens_the_session_picker() {
    use alfonso_core::wire::{
        quick_sessions::described,
        transcript::{ModelEnd, ModelGone},
    };
    let (mut rig, recorder, chat) = session_with(None, opening(false), |recorder| {
        let mut personas = personas_reply();
        described::changes_models(&mut personas["result"]);
        recorder.script.always("session.personas", personas);
    });
    seed(
        &mut rig,
        &chat,
        SendState::ModelGone(ModelGone {
            end: ModelEnd::NotSignedIn,
            model: None,
        }),
        Vec::new(),
    );
    let button = format!("sent-{}-{ID}", Does::ChooseModel.key());
    click_status(&mut rig, &button);
    rig.until("the quick session’s model picker", |rig| {
        matches!(
            *rig.rt.state.windows.first().dialog,
            Some(crate::dialog::Dialog::ChooseModel(_))
        )
    });
    assert!(!recorder.received_change("session.set_model"));
}

#[test]
fn quick_outbox_program_refusal_still_offers_an_edit_or_delete() {
    use alfonso_core::wire::outbox::NeedsProgram;
    let (mut rig, _, chat) = session(None, false);
    seed(
        &mut rig,
        &chat,
        SendState::NeedsProgram(NeedsProgram {
            switched_off: false,
            broken: false,
            reason: None,
        }),
        Vec::new(),
    );
    rig.until("a way to put away the message", |rig| {
        !status_controls(rig, ID).is_empty()
    });
    let controls = status_controls(&rig, ID);
    for does in [Does::InstallProgram, Does::ProgramSettings] {
        assert!(!controls.contains(&format!("sent-{}-{ID}", does.key())));
    }
    assert!(
        [Does::Edit, Does::Delete]
            .into_iter()
            .any(|does| { controls.contains(&format!("sent-{}-{ID}", does.key())) })
    );
}

#[test]
fn quick_outbox_retry_sends_the_original_id_once() {
    let (mut rig, recorder, chat) = session(None, false);
    recorder
        .script
        .queue_made(SEND, json!({"ok":true, "clientMessageId": ID}));
    let reply = recorder.hold_next(SEND);
    seed(
        &mut rig,
        &chat,
        SendState::TryLater("not accepted yet".into()),
        Vec::new(),
    );
    crate::gate::take_authorized();
    click_status(&mut rig, &format!("sent-retry-{ID}"));
    assert_eq!(crate::gate::take_authorized().len(), 1);
    rig.until("the send reached the session", |_| {
        recorder.received_change(SEND)
    });
    assert!(rect_of(&rig.rt, &format!("sent-retry-{ID}")).is_none());
    reply.send(()).unwrap();
    rig.until("the attempt settled", |rig| {
        rig.host()
            .chats
            .sent
            .get(ID)
            .is_none_or(|sent| sent.state != SendState::Sending)
    });
    let sent = changes(&recorder, SEND);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["clientMessageId"], ID);
    assert_eq!(sent[0]["session"], chat.session());
    assert_eq!(sent[0]["harness"], chat.harness());
}

#[test]
fn quick_outbox_cost_declined_needs_a_press_and_a_new_id() {
    let (mut rig, recorder, chat) = session(None, false);
    seed(&mut rig, &chat, SendState::Sending, Vec::new());
    rig.rt.update(|s, _| {
        let outbox = &mut s.data.quick_sessions.chats.sent;
        let sent = outbox.get(ID).unwrap();
        let mut reply = subc_protocol::ErrorBody::new("runner_refused", "refused");
        reply.detail = Some(json!({
            "class": "transient", "runnerCode": "spend_limit_reached",
            "limit": {"reason": "declined"},
        }));
        let delivery = sent.recorded_delivery(Err(subc_client_rs::CallError::Module(reply)));
        outbox.apply_delivery(ID, delivery);
    });
    rig.until("the cost refusal and its choices", |rig| {
        top_of(
            &rig.rt,
            "You didn’t allow what this message costs, so it wasn’t sent.",
        )
        .is_some()
            && ["retry", "edit", "delete"]
                .into_iter()
                .all(|choice| rect_of(&rig.rt, &format!("sent-{choice}-{ID}")).is_some())
    });
    assert!(!recorder.received_change(SEND));
    recorder.script.queue_made(SEND, json!({"ok": true}));
    click_status(&mut rig, &format!("sent-retry-{ID}"));
    rig.until("a new send after the press", |_| {
        recorder.received_change(SEND)
    });
    let sent = changes(&recorder, SEND);
    assert_eq!(sent.len(), 1);
    assert_ne!(sent[0]["clientMessageId"].as_str().unwrap(), ID);
    assert_eq!(sent[0]["session"], chat.session());
}

#[test]
fn quick_outbox_is_read_from_the_saved_file_without_a_send() {
    let folder = crate::approvals_under_way::folder::Folder::new("quick-outbox-restart");
    let (mut rig, _, chat) = session(Some(folder.path()), false);
    let photo = picture();
    seed(&mut rig, &chat, SendState::Sending, vec![photo.clone()]);
    rig.until("the sending message on disk", |_| {
        crate::drafts::DraftsFile::open(Some(folder.path()))
            .sent()
            .contains_key(Subject::quick(&chat).key())
    });
    drop(rig);
    let (mut rig, recorder, _) = session(Some(folder.path()), false);
    rig.until("the outgoing row restored", |rig| {
        top_of(&rig.rt, "Words from the outgoing row").is_some()
            && top_of(&rig.rt, alfonso_core::wire::unsent::MAY_NOT_HAVE_ARRIVED).is_some()
    });
    let sent = rig.host().chats.sent.get(ID).unwrap();
    assert_eq!(sent.files, [photo]);
    assert_eq!(
        sent.state,
        SendState::Unknown(alfonso_core::wire::unsent::CLOSED_WHILE_SENDING.into())
    );
    assert!(!recorder.received_change(SEND));
}

#[test]
fn quick_chat_restarts_a_first_send_as_an_unconfirmed_draft_not_an_outbox_row() {
    let folder = crate::approvals_under_way::folder::Folder::new("quick-first-send-restart");
    let page = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/phone-reader-quick-session-v1/model-runner-01-page.json"
    )))
    .unwrap();
    let opening = json!(Sample::of_page(&page).opening());
    let (mut rig, recorder, chat) = session_with(Some(folder.path()), opening.clone(), |_| {});
    let photo = picture();
    let words = "Words paused during the first Send";
    let pane = area::visit(&rig.rt.state, FIRST)
        .unwrap()
        .chat_shown()
        .unwrap();
    let field = chat_words_key(pane, ChatRef::Quick(&chat));
    rig.until("the message field", |rig| {
        rect_of(&rig.rt, &field).is_some()
    });
    rig.rt.update(move |_, tx| tx.focus(field, true));
    rig.frames(2);
    rig.rt.key(rune::KeyEvent {
        key: rune::Key::Text(words.into()),
        mods: rune::Mods::default(),
    });
    rig.rt.update(|s, _| {
        let drafts = &mut s.data.quick_sessions.chats;
        drafts.draft_mut(1, &chat).files.staged.push(photo.clone());
        drafts.edited(1, &chat);
    });
    recorder
        .script
        .queue_reply(Archive::ChatV2, "model-runner-06-upload-begin");
    recorder
        .script
        .queue_made("upload.chunk", json!({"committed": photo.bytes.len()}));
    recorder
        .script
        .queue_reply(Archive::ChatV2, "model-runner-08-upload-finish");
    recorder.script.queue_made(SEND, json!({"ok":true}));
    let _answer = recorder.hold_next(SEND);
    rig.until("the composer can send the words and picture", |rig| {
        !chats::send::held_back(&rig.rt.state, FIRST, &chat)
            && rig
                .host()
                .chats
                .draft(1, &chat)
                .is_some_and(|draft| draft.words.after.text == words)
    });
    rig.frames(2);
    settle_gate(&mut rig);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    physical_return(&mut rig.rt);
    assert_eq!(
        crate::gate::take_attempted().len(),
        1,
        "Return reached the gate"
    );
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "the gate admitted Send"
    );
    rig.until("the first send in flight", |_| {
        recorder.received_change(SEND)
    });
    rig.rt
        .update(|s, _| assert!(!crate::drafts::lost_by_closing(s)));
    drop(rig);

    let (mut rig, recorder, chat) = session_with(Some(folder.path()), opening, |_| {});
    rig.until("the original unconfirmed draft", |rig| {
        rig.host().chats.draft(1, &chat).is_some_and(|draft| {
            draft.words.after.text == words
                && draft.files.staged == [photo.clone()]
                && draft.possibly_received()
        })
    });
    assert!(
        rig.host()
            .chats
            .sent
            .for_agent(Subject::quick(&chat).key())
            .next()
            .is_none()
    );
    assert_eq!(rig.host().chats.pending(&chat).count(), 0);
    assert!(!recorder.received_change(SEND));
}

#[test]
fn quick_chat_unknown_message_from_another_device_offers_only_delete_and_respects_stays() {
    let (mut rig, recorder, chat) = session(None, true);
    let delete = format!("sent-delete-{REMOTE_ID}");
    rig.until("the other device's message", |rig| {
        rect_of(&rig.rt, &delete).is_some()
    });
    assert_eq!(
        status_controls(&rig, REMOTE_ID).as_slice(),
        std::slice::from_ref(&delete)
    );
    assert!(rig.host().chats.sent.get(REMOTE_ID).is_none());
    recorder.script.queue_made(
        "session.chat_take_back",
        json!({
            "result":{"gone":[],"stays":{(REMOTE_ID):"still_unknown"}}
        }),
    );
    let answer = recorder.hold_next("session.chat_take_back");
    crate::gate::take_authorized();
    click_status(&mut rig, &delete);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    rig.until("the take-back went out", |_| {
        recorder.received_change("session.chat_take_back")
    });
    assert!(top_of(&rig.rt, CAPTION).is_some());
    answer.send(()).unwrap();
    rig.until("the take-back answered with no message gone", |rig| {
        rig.host().chats.take_back_answers == [Vec::<String>::new()]
    });
    assert!(
        rig.rt
            .state
            .data
            .held_chat_list(&chat.listed())
            .unwrap()
            .held()
            .entry(REMOTE_ID)
            .is_some()
    );
    assert!(rect_of(&rig.rt, &delete).is_some());
    assert_eq!(
        changes(&recorder, "session.chat_take_back"),
        [json!({
            "harness": chat.harness(), "session": chat.session(), "ids": [REMOTE_ID]
        })]
    );
    assert!(!recorder.received_change(SEND));
}

#[test]
fn quick_outbox_is_removed_from_disk_after_the_session_is_retired() {
    use alfonso_core::panes::quick_sessions::{Retired, RetirementCause};
    let folder = crate::approvals_under_way::folder::Folder::new("quick-outbox-retired");
    let (mut rig, _, chat) = session(Some(folder.path()), false);
    seed(
        &mut rig,
        &chat,
        SendState::NotSent("not accepted".into()),
        Vec::new(),
    );
    let is_saved = || {
        crate::drafts::DraftsFile::open(Some(folder.path()))
            .sent()
            .contains_key(Subject::quick(&chat).key())
    };
    rig.until("the outgoing record on disk", |_| is_saved());
    rig.rt.update(|s, _| {
        let gone = s.data.quick_sessions.chats.retire_rows(&[Retired {
            key: row_key(A, "qs_a"),
            cause: RetirementCause::WatchDeletion,
        }]);
        assert_eq!(gone.as_slice(), std::slice::from_ref(&chat));
    });
    rig.until("the outgoing record removed from disk", |_| !is_saved());
}

#[test]
fn fonsos_chat_unknown_message_from_another_device_offers_only_delete() {
    use alfonso_core::views::{Component, Node};
    let mut rig = Rig::new();
    rig.rt.update(|s, _| {
        crate::screen_tests::paired_reads::live_sample_fleet(s);
        let agent = s.model.agents[0].id.clone();
        let chat = ("opencode2".into(), "phone-outbox".into());
        crate::chat::served::lives_in(s, &agent, &chat);
        s.show_alone(agent.clone());
        s.set_shown_root(Node::Group {
            id: 1,
            agent,
            root: Box::new(Node::pane(2, Component::Chat)),
        });
        s.data.hold_chat_as(
            &chat,
            &serde_json::from_value(opening(true)).unwrap(),
            s.app_clock_ms(),
        );
    });
    let delete = format!("sent-delete-{REMOTE_ID}");
    rig.until(
        "the Delete button under the other device’s message",
        |rig| rect_of(&rig.rt, &delete).is_some(),
    );
    assert_eq!(status_controls(&rig, REMOTE_ID), [delete]);
    assert!(rig.rt.state.data.outbox.get(REMOTE_ID).is_none());
}
