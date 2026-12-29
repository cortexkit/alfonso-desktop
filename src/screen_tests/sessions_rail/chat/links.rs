//! A file that a quick session on a paired computer names is that computer's.
//! A link to it, in the chat or on the page of a call, says so and reads
//! nothing here, also while the computer is away.

use alfonso_core::history::Document;
use alfonso_core::panes::words::{LinkOrigin, Machine};

use super::*;
use crate::dialog::Dialog;
use crate::panes::document::open_link;
use crate::source::quick_sessions::tests::HERE;

const PATH: &str = "/Users/ada/notes.md";

fn with_a_link(page: &mut Value) {
    let messages = page["result"]["messages"].as_array_mut().unwrap();
    let answer = messages.last_mut().unwrap();
    let words = format!("The plan is in [the notes]({PATH}).");
    answer["text"] = json!(words);
    // Else its words are a note on the work, whose link may not show.
    answer["replyMethod"] = json!("text");
    let parts = answer["parts"].as_array_mut().unwrap();
    parts.last_mut().unwrap()["text"] = json!(words);
}

/// What the reader has open. Closes it.
#[track_caller]
fn read(rig: &mut Rig) -> Document {
    rig.frames(3);
    let Some(Dialog::Document(view)) = &*rig.rt.state.windows.first().dialog else {
        panic!("no reader is open; drawn: {:?}", drawn_texts(&rig.rt))
    };
    let document = view.original.clone();
    if matches!(document, Document::Elsewhere { .. }) {
        assert!(drawn_text(&rig.rt, "This file is on Studio."));
        assert!(!drawn_text(&rig.rt, "Open in…"));
    }
    rig.rt.update(|s, tx| s.close_dialog(tx.window_key()));
    rig.frames(2);
    document
}

#[test]
fn a_file_a_paired_session_names_is_never_read_here() {
    let there = Document::Elsewhere {
        path: PATH.into(),
        computer: Some("Studio".into()),
    };
    let (mut rig, a) = listed(Runner::ModelRunner);
    queue_chat_with(&a, Runner::ModelRunner, Archive::ChatV2, with_a_link);
    click_row(&mut rig.rt, A, "qs_a");
    let chat = shown(&rig).expect("the row's chat shows");
    let link = |rig: &Rig| {
        let mut elements = rig.rt.elements().into_iter();
        let found = elements.find(|e| {
            let shown = !e.exiting && !e.inert && e.visible[3] > 0.;
            shown && e.role == "link" && e.label.as_deref() == Some("the notes")
        });
        found.map(|e| e.rect)
    };
    rig.until("the link in the chat", |rig| link(rig).is_some());
    rig.settle();
    let at = link(&rig).unwrap();
    crate::screen_tests::click(&mut rig.rt, at);
    assert_eq!(read(&mut rig), there);

    // The chat stays shown, as its last copy, once its computer is away.
    rig.link("fa", None);
    rig.until("the chat away", |rig| {
        rig.host().chats.held_route(&chat).is_none()
    });
    // Long enough after the first press not to be its double click.
    rig.settle();
    rig.frames(60);
    let at = link(&rig).expect("the last copy keeps its link");
    crate::screen_tests::click(&mut rig.rt, at);
    assert_eq!(read(&mut rig), there);
    assert!(rig.rt.state.documents.reads.is_empty());

    // The same session on this computer names a file that is read here.
    let (harness, _) = chat.pair();
    let origin = LinkOrigin {
        chat: Some((harness, format!("{}\n{HERE}", chat.session()))),
        ..LinkOrigin::default()
    };
    rig.rt.update(|s, tx| {
        // That it is asked for is all that counts here.
        *s.live = None;
        open_link(s, PATH, origin, None, tx);
    });
    let here = Document::File {
        path: PATH.into(),
        line: None,
        last_line: None,
        // No other module knows the session by that name.
        from: None,
    };
    assert_eq!(read(&mut rig), here);
    assert_eq!(rig.rt.state.documents.reads, [here]);
}

/// A room's post says which computer it was written on, and its Fonso may
/// have moved since: the post counts, not where the Fonso is now. A computer
/// that nobody here knows is another one, under the name that came with it.
#[test]
fn a_file_in_a_rooms_post_is_on_the_computer_it_was_written_on() {
    let (rig, _) = listed(Runner::ModelRunner);
    let data = &rig.rt.state.data;
    let on = |id: &str, name: Option<&str>| {
        let origin = LinkOrigin {
            written_on: Some(Machine {
                id: id.into(),
                name: name.map(str::to_owned),
            }),
            // This one's chat is on another computer than the post names here.
            chat: Some(("broca".into(), format!("ses\n{A}"))),
            ..LinkOrigin::default()
        };
        data.words_elsewhere(&origin).map(|other| other.name)
    };
    assert_eq!(on(HERE, Some("Studio")), None);
    assert_eq!(on(A, None), Some(Some("Studio".into())));
    let unknown = "0123456789abcdef0123456789abcdef";
    assert_eq!(on(unknown, Some("Birch")), Some(Some("Birch".into())));
    assert_eq!(on(unknown, None), Some(None));
}

#[test]
fn a_link_on_a_page_of_a_paired_sessions_call_is_on_its_computer() {
    let Chat { mut rig, chat, .. } = calls::showing(Runner::OpenCode);
    let rows = calls::call_rows(&rig, &chat);
    click_key(&mut rig.rt, &rows[0]);
    assert!(calls::call_page(&rig).is_some());
    rig.rt
        .update(|s, tx| crate::dialog::call::open_link(s, PATH, tx));
    let read = read(&mut rig);
    assert!(
        matches!(&read, Document::Elsewhere { path, .. } if path == PATH),
        "{read:?}"
    );
    assert!(rig.rt.state.documents.reads.is_empty());
}
