//! Words from another of the person's computers name files there. A link in
//! them opens the reader saying so, and nothing at that path is read, opened
//! or shown here, though this computer has a file at the same path.
//!
//! `ELSEWHERE_CAPTURE=<folder> cargo test -p alfonso-desktop --lib -- \
//!  --ignored capture_a_file_on_another_computer`
//!
//! writes pictures of that reader, on a computer with a graphics device.

use alfonso_core::gate::Gate;
use alfonso_core::wire::artifacts::{Artifacts, Kind, Listing, Row};
use alfonso_core::wire::transcript::Key as Chat;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{outside::Action, scenes::*, *};
use crate::panes::ask_dialog::scenes as asks;
use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};

const HERE_ONLY: &str = "Alfonso can only open files that are on this computer.";

fn home() -> Chat {
    ("broca".into(), "studio-session".into())
}

/// A window with files of its own at the paths the links name, and the first
/// Fonso of its rail.
fn window() -> (Runtime<App>, String) {
    // High enough for a whole question.
    let mut rt = window_of((1400., 1500.));
    let mut agent = String::new();
    rt.update(|s, _| {
        files(s, 180);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        agent = crate::rail::order(&s.model, None)[0].id.clone();
    });
    (rt, agent)
}

/// Puts `agent` on the paired computer studio, whose link answers or, when
/// not `reached`, is down.
fn on_studio(rt: &mut Runtime<App>, agent: &str, reached: bool) {
    let agent = agent.to_owned();
    rt.update(move |s, _| s.data.scene_away(&agent, "studio", reached, &home()));
}

/// Shows `agent`'s chat with one reply, read from wherever its chat is.
fn chat(rt: &mut Runtime<App>, agent: &str, markdown: String) {
    use alfonso_chat::list::sample::Sample;
    let id = agent.to_owned();
    rt.update(move |s, _| {
        let page = serde_json::json!({"result": {
        "historyVersion": 1, "activityToken": "1", "reachedStart": true,
        "version": "1", "diagnostics": {}, "activity": "idle",
        "messages": [
            {"messageId": "asked", "ordinal": 1, "role": "user", "createdAtMs": 1000,
                "parts": [{"type": "text", "partIndex": 0, "partKey": "0",
                    "text": "Where is it?"}]},
            {"messageId": "said", "ordinal": 2, "role": "assistant", "createdAtMs": 2000,
                "completedAtMs": 2000, "replyMethod": "text",
                "parts": [{"type": "text", "partIndex": 0, "partKey": "0", "order": 0,
                    "text": markdown}]},
        ]}});
        s.show_alone(id.clone());
        if s.data.chat_of(&id).is_none() {
            let row = serde_json::json!({
                "agentId": id, "activity": "idle", "pendingAskCount": 0,
                "residence": {"harness": "broca", "session": "local-session",
                    "state": "active"},
            });
            let row = serde_json::from_value(row).unwrap();
            s.data.residences.rows.insert(id.clone(), row);
        }
        let chat = s.data.chat_of(&id).expect("its chat");
        s.data.hold_chat_list(&chat, &Sample::of_page(&page));
    });
    settle(rt, 6);
}

#[track_caller]
fn press(rt: &mut Runtime<App>, label: &str) {
    let rect = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "link" && e.label.as_deref() == Some(label) && e.visible[3] > 0.)
        .unwrap_or_else(|| {
            let texts = rt.elements().into_iter().filter_map(|e| e.text);
            let texts: Vec<_> = texts.filter(|text| !text.is_empty()).collect();
            panic!("missing link {label}; drawn: {texts:?}")
        })
        .visible;
    click(rt, rect);
    settle(rt, 3);
}

fn shortcut(rt: &mut Runtime<App>, key: char, alt: bool, shift: bool) {
    rt.key(KeyEvent {
        key: Key::Command(key),
        mods: Mods {
            cmd: true,
            alt,
            shift,
            ..Mods::default()
        },
    });
    settle(rt, 2);
}

/// The document on top.
fn shown(rt: &Runtime<App>) -> Option<Document> {
    let dialog = &*rt.state.windows.first().dialog;
    Some(opened_in(dialog.as_ref()?)?.document.clone())
}

fn drawn(rt: &Runtime<App>, words: &str) -> bool {
    let mut texts = rt.elements().into_iter().filter_map(|e| e.text);
    texts.any(|text| text.contains(words))
}

/// The reader says that `path` is on studio, and offers nothing of a file
/// but its path.
#[track_caller]
fn says_it_is_on_studio(rt: &Runtime<App>, path: &str) {
    assert_eq!(
        shown(rt),
        Some(Document::Elsewhere {
            path: path.into(),
            computer: Some("studio".into()),
        })
    );
    let what = if path.ends_with('/') {
        "folder"
    } else {
        "file"
    };
    let first = top_of(rt, &format!("This {what} is on studio.")).expect("whose computer it is on");
    let second = top_of(rt, HERE_ONLY).expect("why it isn't shown");
    assert!(first < second);
    assert!(drawn(rt, path), "its path is in the head");
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap();
    assert!(drawn(rt, name), "and its name");
    for label in ["Open in…", "Try again", "Comment on the whole document"] {
        assert!(labelled(rt, label).is_none(), "{label} is offered");
    }
    // A reader under this one keeps its own foot.
    if rt.state.windows.first().covered_dialogs.is_empty() {
        for words in ["Choose app", "Launch default application"] {
            assert!(!drawn(rt, words), "the foot names {words}");
        }
    }
    assert!(labelled(rt, "Copy path").is_some());
    let reads = &rt.state.documents;
    assert!(reads.reads.is_empty(), "read here: {:?}", reads.reads);
    assert!(reads.folder_reads.is_empty());
}

fn local(path: &str, line: Option<u32>, from: Option<Chat>) -> Document {
    Document::File {
        path: path.into(),
        line,
        last_line: None,
        from,
    }
}

#[test]
fn a_file_a_paired_fonso_names_is_said_to_be_on_its_computer_and_only_its_path_is_had() {
    let (mut rt, agent) = window();
    on_studio(&mut rt, &agent, true);
    chat(&mut rt, &agent, format!("[the beds]({SOURCE_PATH}:120)"));
    press(&mut rt, "the beds");
    says_it_is_on_studio(&rt, SOURCE_PATH);

    // The keys do no more than the buttons that aren't there.
    rt.update(|s, _| s.documents.outside = Some(Vec::new()));
    shortcut(&mut rt, 'o', false, false);
    shortcut(&mut rt, 'o', false, true);
    assert_eq!(rt.state.documents.outside.as_deref(), Some(&[][..]));
    assert!(rt.state.windows.first().menu.is_none());
    shortcut(&mut rt, 'c', true, false);
    let copy = Action::File(rules::FileCommand::CopyPath, None);
    assert_eq!(rt.state.documents.outside.take(), Some(vec![copy]));

    outside::start_recording_copies();
    let copy = rect_of(&rt, "reader-copy-path").unwrap();
    click(&mut rt, copy);
    assert_eq!(outside::finish_recording_copies(), [SOURCE_PATH]);
    says_it_is_on_studio(&rt, SOURCE_PATH);
}

#[test]
fn a_folder_a_paired_fonso_names_is_never_listed_here() {
    let (mut rt, agent) = window();
    on_studio(&mut rt, &agent, true);
    chat(&mut rt, &agent, "[the project](/work/garden/)".into());
    press(&mut rt, "the project");
    says_it_is_on_studio(&rt, "/work/garden/");
}

#[test]
fn the_same_link_in_a_chat_of_this_computer_is_read_as_before() {
    let (mut rt, agent) = window();
    chat(&mut rt, &agent, format!("[the beds]({SOURCE_PATH}:120)"));
    let from = rt.state.data.chat_of(&agent);
    assert!(from.is_some());
    press(&mut rt, "the beds");
    let file = local(SOURCE_PATH, Some(120), from);
    assert_eq!(shown(&rt), Some(file.clone()));
    assert_eq!(rt.state.documents.reads, [file]);
    assert!(labelled(&rt, "Open in…").is_some());
    assert!(drawn(&rt, "bed.reserve(120)"));
}

#[test]
fn while_the_way_to_the_computer_is_down_its_chats_files_are_still_its_own() {
    let (mut rt, agent) = window();
    on_studio(&mut rt, &agent, true);
    on_studio(&mut rt, &agent, false);
    assert!(rt.state.data.waiting_to_write(&agent));
    // The Fonso keeps the chat it had, and its words are studio's also without it.
    let origin = rt.state.data.fonso_words(&agent);
    assert_eq!(origin.chat, Some(home()));
    let chatless = LinkOrigin {
        chat: None,
        ..origin.clone()
    };
    for origin in [origin, chatless] {
        rt.update(|s, tx| {
            s.close_dialog(tx.window_key());
            open_link(s, SOURCE_PATH, origin, None, tx);
        });
        settle(&mut rt, 3);
        says_it_is_on_studio(&rt, SOURCE_PATH);
    }
    // The same for what only its chat names, as a worker's page still open
    // does, and for what the reader showed when history opens it again.
    for document in [local(SOURCE_PATH, None, Some(home())), shown(&rt).unwrap()] {
        rt.update(|s, tx| {
            s.close_dialog(tx.window_key());
            open(s, document, Some(tx));
        });
        settle(&mut rt, 3);
        says_it_is_on_studio(&rt, SOURCE_PATH);
    }
}

/// A Fonso held on a computer that the account gives no link to is read here,
/// but its files aren't.
#[test]
fn a_fonso_held_on_a_computer_with_no_link_names_files_there() {
    let (mut rt, agent) = window();
    let place = crate::source::reach::tests::elsewhere(&agent, "a-box", "studio");
    rt.update(|s, _| {
        s.data.places.by_agent.insert(agent.clone(), place);
    });
    chat(&mut rt, &agent, format!("[the beds]({SOURCE_PATH})"));
    press(&mut rt, "the beds");
    says_it_is_on_studio(&rt, SOURCE_PATH);
}

#[test]
fn a_computer_with_no_name_is_another_computer() {
    let (mut rt, _) = window();
    let origin = LinkOrigin {
        computer: Some("unnamed-fingerprint".into()),
        ..LinkOrigin::default()
    };
    rt.update(|s, tx| open_link(s, SOURCE_PATH, origin, None, tx));
    settle(&mut rt, 3);
    assert!(top_of(&rt, "This file is on another computer.").is_some());
    assert!(rt.state.documents.reads.is_empty());
}

/// A card's words, opened whole, keep whose they are.
#[test]
fn a_link_in_a_cards_words_is_its_chats() {
    use crate::chat::items::{Arrival, Party};
    use alfonso_core::panes::words::Mark;
    let (mut rt, agent) = window();
    on_studio(&mut rt, &agent, true);
    let card = Arrival {
        id: "notice".into(),
        from: Party::Mark(Mark::Notice, None),
        to: None,
        reading: Default::default(),
        subject: None,
        lead: None,
        text: format!("Read [the beds]({SOURCE_PATH}) first."),
        time: String::new(),
        urgent: false,
        ended: None,
        status: None,
    };
    rt.update(|s, tx| {
        let origin = crate::chat::origin::of_chat(s, &agent, tx);
        crate::chat::arrival::open(s, Some(&agent), &card, origin, tx);
    });
    settle(&mut rt, 3);
    press(&mut rt, "the beds");
    says_it_is_on_studio(&rt, SOURCE_PATH);
}

#[test]
fn a_link_in_an_asks_words_is_on_the_computer_of_the_fonso_that_asked() {
    let (mut rt, _) = window();
    let mut agent = String::new();
    rt.update(|s, _| {
        let mut ask = asks::long_ask(s, 0);
        ask.context = Some(format!("The plan is in [the beds]({SOURCE_PATH})."));
        // A long thread would scroll the context out of sight.
        ask.thread = Vec::new();
        agent.clone_from(&ask.agent);
        s.data.scene_away(&agent, "studio", true, &home());
        asks::show_long(s, ask, 980., None);
    });
    settle(&mut rt, 5);
    press(&mut rt, "the beds");
    says_it_is_on_studio(&rt, SOURCE_PATH);
}

/// A file sent in the chat is read from its computer, and so a link in it
/// names a file there.
#[test]
fn a_link_in_a_file_of_the_chat_is_on_the_chats_computer() {
    let (mut rt, agent) = window();
    on_studio(&mut rt, &agent, true);
    rt.update(|s, tx| {
        let words = format!("See [the beds]({SOURCE_PATH}).");
        let sent = Reply::ChatFile("text/markdown".into(), words.into_bytes());
        s.documents.samples.insert("sent".into(), sent);
        let document = Document::ChatFile {
            chat: home(),
            sha256: "sent".into(),
            name: "notes.md".into(),
            mime: Some("text/markdown".into()),
        };
        open(s, document, Some(tx));
    });
    settle(&mut rt, 4);
    rt.update(|s, _| s.documents.reads.clear());
    press(&mut rt, "the beds");
    says_it_is_on_studio(&rt, SOURCE_PATH);
}

/// Opens the review of a file by its path that a paired computer lists.
#[test]
fn a_reviewed_file_is_on_the_computer_that_lists_the_review() {
    let (mut rt, agent) = window();
    on_studio(&mut rt, &agent, true);
    rt.update(|s, tx| {
        s.data.scene_paired("scene-computer");
        s.data
            .review_found("review_path", Some("scene-computer"), None);
        let listed = listed::Listed {
            pane: 2,
            list: agent.clone(),
            row: "review_path".into(),
        };
        listed::open(s, local(SOURCE_PATH, None, None), listed, tx);
    });
    settle(&mut rt, 3);
    let on = shown(&rt);
    assert!(
        matches!(&on, Some(Document::Elsewhere { path, .. }) if path == SOURCE_PATH),
        "{on:?}"
    );
    assert!(rt.state.documents.reads.is_empty());
}

/// A post says who wrote it, and the app knows where that Fonso is.
#[test]
fn a_link_in_a_post_is_on_the_computer_of_the_fonso_that_wrote_it() {
    use alfonso_core::wire::rooms::{EventMember, Happening, Identity};
    let (mut rt, agent) = window();
    on_studio(&mut rt, &agent, true);
    rt.update(|s, _| {
        crate::live_room_posts_readings(s);
        crate::pane_alone(s, crate::views::Component::Room);
        let feed = s.sample_picked_room_feed();
        let read = feed.read.as_mut().unwrap().as_mut().unwrap();
        let events = read.events.iter_mut().rev();
        let mut posts = events.filter(|event| matches!(event.what, Happening::Post { .. }));
        let post = posts.next().expect("a post in the sample");
        let Happening::Post { text, .. } = &mut post.what else {
            unreachable!()
        };
        *text = format!("Read [the beds]({SOURCE_PATH}) first.");
        let author = post.author.get_or_insert_with(|| {
            EventMember::from(Identity {
                harness: "broca".into(),
                session: agent.clone(),
            })
        });
        author.agent = Some(agent.clone());
        *s.data.room_rows_version += 1;
    });
    settle(&mut rt, 5);
    press(&mut rt, "the beds");
    says_it_is_on_studio(&rt, SOURCE_PATH);
}

/// A stored file's links are of the computer it is stored on.
#[test]
fn a_link_in_a_stored_file_is_on_the_computer_that_lists_it() {
    let (mut rt, _) = window();
    rt.update(|s, tx| {
        let mut listing = Listing::default();
        let plan = Row {
            id: "art_plan".into(),
            title: "Plan.md".into(),
            kind: Kind::Markdown,
            detail: String::new(),
            at: 0,
            artifact: None,
            review: None,
            owner: None,
        };
        listing.rows.push(plan.into());
        let mut there = Artifacts::default();
        there.by_agent.insert("clio".into(), listing);
        s.data
            .remote_artifacts
            .insert("scene-computer".into(), there);
        let words = format!("See [the beds]({SOURCE_PATH}).").into_bytes();
        let described = Described {
            title: "Plan.md".into(),
            mime: "text/markdown".into(),
            made_by: None,
            byte_count: Some(words.len() as u64),
            source_path: None,
            kind: "file".into(),
            url: None,
        };
        let content = Content::Bytes {
            mime: "text/markdown".into(),
            bytes: Arc::new(words),
            sealed: true,
            at: std::time::Instant::now(),
        };
        sample_artifact(s, "art_plan", described, content);
        let id = "art_plan".into();
        open(s, Document::Artifact { id }, Some(tx));
    });
    settle(&mut rt, 4);
    rt.update(|s, _| s.documents.reads.clear());
    press(&mut rt, "the beds");
    assert!(matches!(shown(&rt), Some(Document::Elsewhere { .. })));
    assert!(rt.state.documents.reads.is_empty());
}
