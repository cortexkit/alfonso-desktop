use super::*;
use crate::chat::say_media;
use alfonso_core::{
    history::Document,
    wire::{
        Op,
        artifacts::{self, Address, Content, Described},
    },
};
use std::{cell::RefCell, rc::Rc, sync::mpsc};

const ART: &str = "art_1234abcd";
const FILE: &str = "art_gate_log";
/// What the recorded message sent, by its row: a picture, a link and a file.
const PICTURE: &str = "say-media-m2#ccall_say:say:media-0";
const LINK: &str = "say-media-m2#ccall_say:say:media-1";
const CHIP: &str = "say-media-m2#ccall_say:say:media-2";

fn media_of(message: &mut transcript::Message) -> &mut Vec<transcript::SayMedia> {
    message
        .parts
        .iter_mut()
        .find_map(|part| match part {
            transcript::Part::Message(said) => Some(&mut said.media),
            _ => None,
        })
        .unwrap()
}

fn recording() -> Vec<transcript::Message> {
    let mut page = transcript::page_messages(include_bytes!(
        "../../../fixtures/phone-reader-say-v3/06-newest-page-with-records.json"
    ));
    let mut say = page.remove(1);
    // The pinned reply includes a picture and a link, but no file.
    media_of(&mut say).push(transcript::SayMedia {
        kind: "file".into(),
        name: Some("gate.log".into()),
        mime: Some("text/plain".into()),
        artifact: Some(FILE.into()),
        ..Default::default()
    });
    let mut far = say.clone();
    far.message_id = "far-say".into();
    far.ordinal = Some(1);
    media_of(&mut far)[0].artifact = Some("never-read-from-here".into());
    say.ordinal = Some(130);
    let between = (2..130).map(|i| {
        let mut user = page[0].clone();
        user.message_id = format!("between-{i}");
        user.ordinal = Some(i);
        user
    });
    std::iter::once(far).chain(between).chain([say]).collect()
}

async fn artifact(id: &str, title: &str, mime: &str, bytes: Vec<u8>) -> (Described, Content) {
    let count = bytes.len() as u64;
    // Keep the recorded reply envelope, with a different file in its stat.
    let mut stat: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/artifact-range-v1/stat-sealed.json"
    ))
    .unwrap();
    let reply = &mut stat["reply"];
    reply["result"]["artifactId"] = id.into();
    reply["result"]["title"] = title.into();
    reply["result"]["size"] = count.into();
    reply["result"]["mime"] = mime.into();
    // The sample's checksum describes its original range.bin, not these bytes.
    reply["result"].as_object_mut().unwrap().remove("sha256");
    let content = artifacts::read_bytes_with(&Address::Artifact(id.into()), |op, params| {
        assert_eq!(params["artifactId"], id);
        std::future::ready(Ok(match op {
            Op::CoreArtifactStat => serde_json::to_vec(reply).unwrap(),
            Op::CoreArtifactRange => bytes.clone(),
            other => panic!("unexpected artifact read: {other:?}"),
        }))
    })
    .await
    .unwrap();
    let described = Described {
        made_by: None,
        kind: "file".into(),
        title: title.into(),
        mime: mime.into(),
        url: None,
        byte_count: Some(count),
        source_path: None,
    };
    (described, content)
}

fn show(s: &mut App, agent: &str, messages: &[transcript::Message]) {
    let page = crate::chat::served::page(&crate::chat::served::rows::rows(messages));
    crate::chat::scenes::give_page(s, agent, &page, Level::Conversation);
}

fn ring_step(rt: &mut Runtime<App>, agent: &str, arrow: Key, key: &str) {
    press_key(rt, arrow);
    let chat = rt.state.chat_reader(crate::state::FIRST, 2, agent).unwrap();
    assert_eq!(chat.ringed(), Some(key), "keyboard reading order");
    frame_until(
        rt,
        |rt| {
            rt.state
                .chat_reader(crate::state::FIRST, 2, agent)
                .unwrap()
                .ring_in_sight(key, 2)
                && rt
                    .elements()
                    .iter()
                    .any(|e| e.key.as_deref() == Some(key) && e.item_selected && !e.exiting)
        },
        &format!("the ring is drawn on {key} in the viewport"),
    );
}

#[tokio::test]
async fn say_media_in_sight_draws_the_picture_and_opens_the_same_readers() {
    let (photo, png) = artifact(
        ART,
        "Gate chart.png",
        "image/png",
        crate::chat::scenes::map_png(640, 360, 0),
    )
    .await;
    let (file, plain) =
        artifact(FILE, "gate.log", "text/plain", b"The gate passed.".to_vec()).await;
    let thumb = say_media::preview(png.clone()).expect("picture bytes can be decoded");
    let mut messages = recording();
    let mut unstored = messages.last().unwrap().clone();
    media_of(&mut unstored)[0].artifact = None;
    let stored = std::mem::replace(messages.last_mut().unwrap(), unstored);
    let reads = Rc::new(RefCell::new(Vec::new()));
    let mut rt = window_of((1400., 1000.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, tx| {
        s.windows.get_mut(tx.window_key()).gate.look_only();
        s.show_alone(agent.clone());
        show(s, &agent, &messages);
        // Keep the pane's viewport when the fixture replaces the held transcript.
        s.chat_pick(tx.window_key(), &agent, Level::Conversation);
        tx.focus(pane_key(2), false);
        let calls = reads.clone();
        say_media::test_reads(s, move |id| {
            let (send, receive) = mpsc::channel();
            calls.borrow_mut().push((id.to_owned(), send));
            receive
        });
        crate::panes::document::sample_artifact(s, ART, photo, png);
        crate::panes::document::sample_artifact(s, FILE, file, plain);
    });
    frame_until(
        &mut rt,
        |rt| rect_of(rt, PICTURE).is_some(),
        "the unstored picture placeholder is drawn",
    );
    assert!(
        reads.borrow().is_empty(),
        "the visible picture has not been stored, and the other picture is far away"
    );
    assert!(rect_of(&rt, "say-media-far-say#ccall_say:say:media-0").is_none());
    assert!(labelled(&rt, "Open picture: Picture").is_none());

    *messages.last_mut().unwrap() = stored;
    rt.update(|s, _| show(s, &agent, &messages));
    frame_until(
        &mut rt,
        |_| !reads.borrow().is_empty(),
        "the stored picture was asked for",
    );
    let mut calls = reads.borrow_mut();
    assert_eq!(
        calls.len(),
        1,
        "neither the file, the link nor the old picture is read in the chat"
    );
    let (id, reply) = calls.pop().unwrap();
    assert_eq!(id, ART);
    drop(calls);
    reply.send(Ok(thumb)).unwrap();
    frame_until(
        &mut rt,
        |rt| rect_of(rt, &format!("{PICTURE}-pixels")).is_some(),
        "the read draws pixels instead of the picture placeholder",
    );
    assert_eq!(&rect_of(&rt, PICTURE).unwrap()[2..], &[260., 146.25]);
    assert!(labelled(&rt, "Open link: Gate run").is_some());
    assert!(labelled(&rt, "Open file: gate.log").is_some());

    let picture_rect = labelled(&rt, "Open picture: Picture").unwrap();
    click(&mut rt, picture_rect);
    frame_until(
        &mut rt,
        |rt| rect_of(rt, "reader-picture").is_some_and(|r| r[2] > 0.),
        "the picture opens in the picture reader",
    );
    assert_eq!(
        rt.state.documents.reads.last(),
        Some(&Document::Artifact { id: ART.into() })
    );
    press_key(&mut rt, Key::Escape);
    frame_until(
        &mut rt,
        |rt| rect_of(rt, CHIP).is_some(),
        "closing the reader returns to the chat",
    );

    rt.update(|_, tx| tx.focus(pane_key(2), false));
    frame_until(
        &mut rt,
        |rt| keyboard_at(rt) == Some(pane_key(2)),
        "the chat has keyboard focus",
    );
    ring_step(&mut rt, &agent, Key::Up, CHIP);
    ring_step(&mut rt, &agent, Key::Up, LINK);
    ring_step(&mut rt, &agent, Key::Up, PICTURE);
    ring_step(&mut rt, &agent, Key::Down, LINK);
    ring_step(&mut rt, &agent, Key::Down, CHIP);
    press_key(&mut rt, Key::Enter);
    frame_until(
        &mut rt,
        |rt| top_of(rt, "The gate passed.").is_some(),
        "Return opens the file in the document reader",
    );
    assert_eq!(
        rt.state.documents.reads.last(),
        Some(&Document::Artifact { id: FILE.into() })
    );
    assert!(
        reads.borrow().is_empty(),
        "redrawing the chat must not ask for more previews"
    );
}

/// A message that doesn't say how large its picture is: the frame is decided
/// before the picture comes and keeps its size, whether it comes or not. The
/// next time the chat shows, the frame is the picture's own.
#[tokio::test]
async fn a_sent_picture_of_unknown_size_keeps_the_frame_it_was_first_drawn_with() {
    for comes in [true, false] {
        let png = crate::chat::scenes::map_png(300, 480, 0);
        let (_, png) = artifact(ART, "Gate chart.png", "image/png", png).await;
        let mut messages = recording();
        let picture = &mut media_of(messages.last_mut().unwrap())[0];
        (picture.width, picture.height) = (None, None);
        let mut rt = window_of((1400., 1000.));
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        let reply = Rc::new(RefCell::new(None));
        let waits = reply.clone();
        rt.update(|s, tx| {
            s.show_alone(agent.clone());
            show(s, &agent, &messages);
            s.chat_pick(tx.window_key(), &agent, Level::Conversation);
            say_media::test_reads(s, move |_| {
                let (send, receive) = mpsc::channel();
                *waits.borrow_mut() = Some(send);
                receive
            });
        });
        frame_until(
            &mut rt,
            |rt| reply.borrow().is_some() && rect_of(rt, PICTURE).is_some(),
            "the picture was asked for",
        );
        settle(&mut rt, 5);
        let frames = |rt: &Runtime<App>| [PICTURE, LINK, CHIP].map(|key| rect_of(rt, key).unwrap());
        let before = frames(&rt);
        assert_eq!(&before[0][2..], &[260., 160.]);
        let read = comes
            .then(|| say_media::preview(png.clone()).unwrap())
            .ok_or(say_media::Missing::ForGood);
        let send = reply.borrow_mut().take().unwrap();
        send.send(read).unwrap();
        if comes {
            frame_until(
                &mut rt,
                |rt| rect_of(rt, &format!("{PICTURE}-pixels")).is_some(),
                "the picture is drawn",
            );
        }
        settle(&mut rt, 5);
        assert_eq!(frames(&rt), before, "came: {comes}");
    }
}

/// Chat pane 2 of a window with the recorded message, and the reads that its
/// picture asked for.
#[allow(clippy::type_complexity)]
fn with_reads() -> (
    Runtime<App>,
    String,
    Rc<RefCell<Vec<mpsc::Sender<Result<say_media::Preview, say_media::Missing>>>>>,
) {
    let messages = recording();
    let mut rt = window_of((1400., 1000.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let reads = Rc::new(RefCell::new(Vec::new()));
    let calls = reads.clone();
    rt.update(|s, tx| {
        s.show_alone(agent.clone());
        show(s, &agent, &messages);
        s.chat_pick(tx.window_key(), &agent, Level::Conversation);
        say_media::test_reads(s, move |id| {
            assert_eq!(id, ART);
            let (send, receive) = mpsc::channel();
            calls.borrow_mut().push(send);
            receive
        });
    });
    asked_for(&mut rt, &reads, 1);
    (rt, agent, reads)
}

fn asked_for<T>(rt: &mut Runtime<App>, reads: &RefCell<Vec<T>>, times: usize) {
    frame_until(
        rt,
        |_| reads.borrow().len() == times,
        &format!("the picture was asked for {times} times"),
    );
}

const COULD_NOT: &str = alfonso_core::panes::say_media::UNREADABLE;

fn pixels(rt: &Runtime<App>) -> bool {
    rect_of(rt, &format!("{PICTURE}-pixels")).is_some()
}

#[tokio::test]
async fn a_picture_the_service_was_away_for_is_asked_for_again_until_it_comes() {
    use say_media::Missing;
    let png = crate::chat::scenes::map_png(640, 360, 0);
    let (_, png) = artifact(ART, "Gate chart.png", "image/png", png).await;
    let (mut rt, agent, reads) = with_reads();
    let fail = |rt: &mut Runtime<App>, at: usize| {
        reads.borrow()[at].send(Err(Missing::ForNow)).unwrap();
        frame_until(
            rt,
            |rt| top_of(rt, COULD_NOT).is_some(),
            "the frame says that the picture couldn't be read",
        );
        settle(rt, 3);
    };
    let frame = rect_of(&rt, PICTURE).unwrap();
    fail(&mut rt, 0);
    assert_eq!(rect_of(&rt, PICTURE).unwrap(), frame);

    rt.frame(20.);
    settle(&mut rt, 3);
    assert_eq!(reads.borrow().len(), 1, "it was asked for before its pause");
    rt.frame(11.);
    asked_for(&mut rt, &reads, 2);
    settle(&mut rt, 3);
    assert!(
        top_of(&rt, COULD_NOT).is_some(),
        "the words went while it was asked for again"
    );
    assert_eq!(rect_of(&rt, PICTURE).unwrap(), frame);

    // Out of sight it isn't asked for, however long that lasts.
    fail(&mut rt, 1);
    rt.update(|s, _| s.chat_files.saw(2, &agent, 0..0));
    rt.frame(1_000.);
    settle(&mut rt, 3);
    assert_eq!(reads.borrow().len(), 2, "it was asked for out of sight");
    rt.update(|s, _| s.chat_files.saw(2, &agent, 0..1_000));
    asked_for(&mut rt, &reads, 3);

    // A new connection doesn't wait for the pause.
    fail(&mut rt, 2);
    rt.update(|s, _| {
        crate::source::connection::connection_changed(
            &mut s.data,
            subc_client_rs::ConnectionState::Restored { epoch: 7 },
        )
    });
    asked_for(&mut rt, &reads, 4);
    let picture = say_media::preview(png).unwrap();
    assert!(reads.borrow()[3].send(Ok(picture)).is_ok());
    frame_until(&mut rt, pixels, "the picture is drawn");
    assert_eq!(rect_of(&rt, PICTURE).unwrap(), frame);
    rt.frame(1_000.);
    settle(&mut rt, 3);
    assert_eq!(
        reads.borrow().len(),
        4,
        "it was asked for once it was there"
    );
}

#[tokio::test]
async fn a_picture_that_is_gone_is_not_asked_for_again() {
    let (mut rt, _, reads) = with_reads();
    reads.borrow()[0]
        .send(Err(say_media::Missing::ForGood))
        .unwrap();
    frame_until(
        &mut rt,
        |rt| top_of(rt, COULD_NOT).is_some(),
        "the frame says that the picture couldn't be read",
    );
    rt.update(|s, _| {
        crate::source::connection::connection_changed(
            &mut s.data,
            subc_client_rs::ConnectionState::Restored { epoch: 7 },
        )
    });
    rt.frame(1_000.);
    settle(&mut rt, 5);
    assert_eq!(reads.borrow().len(), 1);
}

#[tokio::test]
async fn an_original_that_a_press_opened_fills_the_frame_in_the_chat() {
    let png = crate::chat::scenes::map_png(640, 360, 0);
    let (photo, png) = artifact(ART, "Gate chart.png", "image/png", png).await;
    let (mut rt, _, reads) = with_reads();
    rt.update(|s, _| crate::panes::document::sample_artifact(s, ART, photo, png));
    reads.borrow()[0]
        .send(Err(say_media::Missing::ForNow))
        .unwrap();
    frame_until(
        &mut rt,
        |rt| top_of(rt, COULD_NOT).is_some(),
        "the frame says that the picture couldn't be read",
    );
    let picture = labelled(&rt, "Open picture: Picture").unwrap();
    click(&mut rt, picture);
    frame_until(
        &mut rt,
        |rt| rect_of(rt, "reader-picture").is_some_and(|r| r[2] > 0.),
        "the original opens in the picture reader",
    );
    press_key(&mut rt, Key::Escape);
    frame_until(&mut rt, pixels, "the chat draws the picture too");
    assert_eq!(reads.borrow().len(), 1, "nothing more was read");
}
