//! A link in an ask's own words opens, as the same link does in a chat.

use alfonso_core::history::Document;
use alfonso_core::model::ThreadEntry;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::scenes;
use super::*;
use crate::panes::document::scenes::{MARKDOWN_PATH, SOURCE_PATH, files};
use crate::screen_tests::{click, settle, window_of};

/// An ask whose context and whose newest reply each name a file on this
/// computer by a link, as agents do for their evidence.
fn window() -> Runtime<App> {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| {
        files(s, 180);
        let mut ask = scenes::long_ask(s, 0);
        ask.context = Some(format!(
            "The plan is in [the planting plan]({MARKDOWN_PATH})."
        ));
        ask.thread = vec![ThreadEntry {
            who: "agent".into(),
            text: format!("Trajectories: [q1]({SOURCE_PATH}:120), [q2]({SOURCE_PATH})."),
            at_ms: s.model.now - 600,
            attachments: Vec::new(),
            delivered_ms: None,
        }];
        scenes::show_long(s, ask, 980., None);
    });
    settle(&mut rt, 5);
    rt
}

fn press_link(rt: &mut Runtime<App>, label: &str) {
    let rect = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "link" && e.label.as_deref() == Some(label) && e.visible[3] > 0.)
        .unwrap_or_else(|| panic!("the link {label} is drawn"))
        .visible;
    click(rt, rect);
    settle(rt, 3);
}

fn reading(rt: &Runtime<App>) -> Option<(String, Option<u32>)> {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Document(view)) => match &view.original {
            Document::File { path, line, .. } => Some((path.clone(), *line)),
            _ => None,
        },
        _ => None,
    }
}

fn escape(rt: &mut Runtime<App>) {
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

#[test]
fn a_link_in_a_reply_opens_its_file_over_the_ask_and_escape_returns_to_the_ask() {
    let mut rt = window();
    press_link(&mut rt, "q1");
    assert_eq!(
        reading(&rt),
        Some((SOURCE_PATH.to_owned(), Some(120))),
        "the reply's link opened its file at its line"
    );
    escape(&mut rt);
    assert!(
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(_))),
        "closing the file returns to the ask"
    );
}

#[test]
fn a_link_in_the_context_opens_its_file() {
    let mut rt = window();
    press_link(&mut rt, "the planting plan");
    assert_eq!(reading(&rt), Some((MARKDOWN_PATH.to_owned(), None)));
}

/// A closed ask, opened from its Alfonso's list of closed asks, once its whole
/// read has landed: one web page and one file attached.
fn closed_with_attachments() -> Runtime<App> {
    use alfonso_core::model::{Attached, Attachment};

    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        s.documents.outside = Some(Vec::new());
        let mut ask = scenes::long_ask(s, 0);
        ask.attachments = vec![
            Attachment {
                index: 0,
                title: "Antigravity terms, section 6".into(),
                what: Attached::Link {
                    url: "https://antigravity.google/terms/".into(),
                    attached_at_ms: Some(1_700_000_000_000),
                },
            },
            Attachment {
                index: 1,
                title: "Route.md".into(),
                what: Attached::File {
                    artifact: "closed-route".into(),
                    mime: Some("text/markdown".into()),
                    bytes: Some(2048),
                    source_path: None,
                    attached_at_ms: Some(1_700_172_800_000),
                    earlier: Vec::new(),
                },
            },
        ];
        scenes::closed_record(s, ask, None, true);
    });
    settle(&mut rt, 5);
    rt
}

fn press_attachment_row(rt: &mut Runtime<App>, at: usize) {
    let key = format!("attachment-{at}");
    let rect = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key.as_str()) && e.visible[3] > 0.)
        .unwrap_or_else(|| panic!("the closed ask draws {key}"))
        .visible;
    click(rt, rect);
    settle(rt, 3);
}

#[test]
fn the_attachment_list_shows_each_files_own_date() {
    let rt = closed_with_attachments();
    for (at, ms) in [1_700_000_000_000i64, 1_700_172_800_000]
        .into_iter()
        .enumerate()
    {
        let key = format!("attachment-{at}");
        let date = rt
            .state
            .zone()
            .at(ms)
            .unwrap()
            .format("%-d %b %Y, %H:%M")
            .to_string();
        let row = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
            .unwrap();
        assert!(row.label.unwrap().contains(&format!("Attached {date}")));
        assert!(rt.elements().iter().any(|e| !e.exiting
            && e.visible[3] > 0.
            && e.text.as_ref().is_some_and(|t| t.contains(&date)
                && t.contains(if at == 0 {
                    "antigravity.google/terms/"
                } else {
                    "Markdown"
                }))));
    }
}

#[test]
fn a_closed_asks_attached_link_opens_in_the_browser() {
    let mut rt = closed_with_attachments();
    press_attachment_row(&mut rt, 0);
    assert_eq!(
        rt.state.documents.outside.as_deref().unwrap(),
        &[crate::panes::document::outside::Action::Web(
            "https://antigravity.google/terms/".into()
        )],
        "pressing the closed ask's link opened nothing"
    );
}

#[test]
fn a_closed_asks_attached_file_opens_beside_it() {
    let mut rt = closed_with_attachments();
    press_attachment_row(&mut rt, 1);
    let Some(Dialog::Ask(opened)) = &*rt.state.windows.first().dialog else {
        panic!("the closed ask stays open");
    };
    assert_eq!(
        opened.reading_at,
        Some(1),
        "pressing the closed ask's file opened nothing"
    );
    assert!(opened.document.is_some());
}
