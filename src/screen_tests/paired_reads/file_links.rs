//! A link to a file in the chat of a Fonso on a paired computer, pressed in
//! a connected window: the file is said to be on that computer, and neither
//! computer is asked for it.

use alfonso_core::history::Document;

use super::*;
use crate::dialog::Dialog;
use crate::screen_tests::{click, settle};

const PATH: &str = "/Users/ada/notes.md";

fn answer_with_a_link() -> Vec<u8> {
    let mut page = json_of(include_str!(
        "../../../fixtures/phone-reader-broca-renumber-v1/02-after-newest-page.json"
    ));
    let words = format!("The plan is in [the notes]({PATH}).");
    let messages = page["result"]["messages"].as_array_mut().unwrap();
    let answer = messages.last_mut().unwrap();
    answer["text"] = json!(words);
    // Else its words are a note on the work, whose link may not show.
    answer["replyMethod"] = json!("text");
    answer["parts"][0]["text"] = json!(words);
    bytes(&page)
}

fn link(rt: &Runtime<App>) -> Option<[f32; 4]> {
    let mut elements = rt.elements().into_iter();
    let found = elements
        .find(|e| e.role == "link" && e.label.as_deref() == Some("the notes") && e.visible[3] > 0.);
    found.map(|e| e.visible)
}

#[track_caller]
fn says_where_it_is(w: &Paired) {
    let state = &w.rt.state;
    let Some(Dialog::Document(view)) = &*state.windows.first().dialog else {
        panic!("the reader is open")
    };
    let there = Document::Elsewhere {
        path: PATH.into(),
        computer: Some("Workshop".into()),
    };
    assert_eq!(view.original, there);
    assert!(drawn(&w.rt, "This file is on Workshop."));
    assert!(!drawn(&w.rt, "Open in…"));
    assert!(state.documents.reads.is_empty(), "read on this computer");
    let asked = w.here.asked();
    assert!(!asked.iter().any(|asked| asked.names(PATH)));
}

#[test]
fn a_paired_fonsos_file_is_never_read_here_even_once_its_computer_is_away() {
    let workshop = computer(&[&focus_agent()]);
    let session = remote_home(&focus_agent()).1;
    let answer = answer_with_a_link();
    workshop.replace_reply_when(
        "session.transcript_page",
        json!({"session": session}),
        &answer,
    );
    let place = |s: &mut App, agent: &str, link| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, link)],
            (WORKSHOP_BOX, "Workshop"),
        );
    };
    let mut w = window_with(|s, agent| place(s, agent, Some(&workshop)));
    let agent = w.agent.clone();
    w.until("the link in the paired chat", |rt| link(rt).is_some());
    let origin = w.rt.state.data.fonso_words(&agent);
    assert_eq!(origin.chat, Some(remote_home(&agent)));
    let at = link(&w.rt).unwrap();
    click(&mut w.rt, at);
    settle(&mut w.rt, 3);
    says_where_it_is(&w);
    w.rt.update(|s, tx| s.close_dialog(tx.window_key()));

    // The way to the computer goes, and with it what was read of the chat. A
    // page of it that is still open knows it by its name alone.
    w.rt.update(|s, _| place(s, &agent, None));
    w.until("the Fonso waiting for its computer", |rt| {
        rt.state.data.away(&agent) == Some(Away::Waiting)
    });
    let mut unnamed = origin.clone();
    unnamed.agent = None;
    for origin in [origin, unnamed] {
        w.rt.update(|s, tx| {
            crate::panes::document::open_link(s, PATH, origin, None, tx);
        });
        w.idle();
        says_where_it_is(&w);
        w.rt.update(|s, tx| s.close_dialog(tx.window_key()));
    }
}
