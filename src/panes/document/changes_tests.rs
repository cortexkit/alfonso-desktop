//! The cards come from transcript pages recorded by the chat's host and kept
//! byte for byte under `fixtures/`; the diffs they open are local examples, not
//! recorded replies.

use std::{
    cell::RefCell,
    collections::VecDeque,
    future::{Future, poll_fn},
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

use alfonso_core::{
    changes,
    wire::{
        Op,
        artifacts::{self, Address},
    },
};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{
    changes_view::rules as display,
    scenes::{CHANGES_PAGE, changes_chat, changes_items},
    *,
};
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};

// Covers an unchanged rename and a binary file. Separate rows exercise long scrolling.
const DIFF: &str = include_str!("example.diff");
const V1: &[u8] = include_bytes!("../../../fixtures/phone-reader-say-diff-v1/01-newest-page.json");

type Wire = Result<Vec<u8>, subc_client_rs::CallError>;
type Job = Pin<Box<dyn Future<Output = ()>>>;

#[derive(Default)]
struct Sender {
    sent: Vec<(Op, Value)>,
    replies: VecDeque<Wire>,
}

/// A connection that records each request and waits for the test's response.
#[derive(Default)]
pub(super) struct Calls {
    wire: Rc<RefCell<Sender>>,
    pending: Vec<Job>,
}

impl Calls {
    pub(super) fn start(&mut self, id: String) -> ReadSide {
        let (send, receive) = mpsc::channel();
        let wire = self.wire.clone();
        self.pending.push(Box::pin(async move {
            let content = artifacts::read_bytes_with(&Address::Artifact(id), |op, params| {
                wire.borrow_mut().sent.push((op, params));
                poll_fn(|_| {
                    wire.borrow_mut()
                        .replies
                        .pop_front()
                        .map_or(Poll::Pending, Poll::Ready)
                })
            })
            .await;
            let reply = match content {
                Ok(content) => Reply::Stored(None, content),
                Err(reason) => Reply::Failed(reason, true),
            };
            let _ = send.send(crate::source::reader_reads::ReadReply {
                value: reply,
                span: None,
            });
        }));
        self.run();
        ReadSide {
            pending: Some(receive),
            reply: None,
        }
    }

    fn run(&mut self) {
        self.pending.retain_mut(|job| {
            job.as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        });
    }

    fn respond(&mut self, id: &str, bytes: &str) {
        let mut wire = self.wire.borrow_mut();
        wire.replies.push_back(Ok(json!({"result": {
            "artifactId": id, "mime": "text/x-diff", "sealed": true, "size": bytes.len(),
        }})
        .to_string()
        .into_bytes()));
        if !bytes.is_empty() {
            wire.replies.push_back(Ok(bytes.as_bytes().to_vec()));
        }
        drop(wire);
        self.run();
    }
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
    settle(rt, 2);
}

fn letter(rt: &mut Runtime<App>, letter: &str) {
    key(rt, Key::Text(letter.into()));
}

fn chat(size: (f32, f32), page: Option<&[u8]>) -> (Runtime<App>, String) {
    let mut rt = window_of(size);
    let mut id = None;
    rt.update(|s, tx| {
        s.windows.get_mut(tx.window_key()).gate.look_only();
        s.documents.layout = ReaderLayout::default();
        s.documents.diff_calls = Some(Calls::default());
        id = changes_chat(
            s,
            page.map(|page| changes_items(page, s.model.now, s.zone()))
                .unwrap_or_default(),
        );
        tx.focus(crate::holder::pane_key(2), false);
    });
    settle(&mut rt, 3);
    (rt, id.unwrap())
}

fn sent(rt: &Runtime<App>) -> Vec<(Op, Value)> {
    rt.state
        .documents
        .diff_calls
        .as_ref()
        .unwrap()
        .wire
        .borrow()
        .sent
        .clone()
}

fn artifact(rt: &Runtime<App>) -> String {
    let Document::Changes { media } = &active(&rt.state, crate::state::FIRST)
        .expect("the reader opened")
        .document
    else {
        panic!("the reader didn't open changes");
    };
    media.artifact.clone().unwrap()
}

fn respond(rt: &mut Runtime<App>, id: &str, bytes: &str) {
    rt.update(|s, _| {
        s.documents.diff_calls.as_mut().unwrap().respond(id, bytes);
        s.wake_for_poll();
    });
    settle(rt, 3);
}

fn opened(size: (f32, f32), bytes: &str) -> Runtime<App> {
    let (mut rt, agent) = chat(size, Some(CHANGES_PAGE));
    ring_changes(&mut rt, &agent);
    let id = artifact(&rt);
    respond(&mut rt, &id, bytes);
    rt
}

fn ring_changes(rt: &mut Runtime<App>, agent: &str) {
    for _ in 0..32 {
        if rt
            .state
            .chat_reader(crate::state::FIRST, 2, agent)
            .and_then(|chat| chat.ringed())
            .is_some_and(|id| {
                id.starts_with("changes-")
                    && !id.starts_with("changes-repo-")
                    && !id.starts_with("changes-revision-")
            })
        {
            key(rt, Key::Enter);
            return;
        }
        key(rt, Key::Up);
    }
    panic!("the ring did not reach the changes card");
}

#[test]
fn pressing_a_changes_card_and_enter_on_its_ring_open_the_same_diff() {
    let (mut rt, agent) = chat((1200., 1000.), Some(V1));
    let latest = rt.state.chats[&agent].newest_changes().unwrap();
    assert!(
        sent(&rt).is_empty(),
        "drawing the chat must not read a diff"
    );
    rt.update(|_, tx| tx.blur());
    rt.frame(0.);
    let card = rt
        .elements()
        .into_iter()
        .find(|node| node.label.as_deref() == Some(&changes::card_words(&latest)))
        .expect("newest card");
    // Press the body, rather than the separate links in the card's title.
    click(&mut rt, card.rect);
    settle(&mut rt, 2);
    assert_eq!(artifact(&rt), latest.artifact.clone().unwrap());
    assert_eq!(
        sent(&rt),
        [(Op::CoreArtifactStat, json!({"artifactId": latest.artifact}))]
    );
    let id = artifact(&rt);
    respond(&mut rt, &id, DIFF);
    settle(&mut rt, 3);
    assert_eq!(
        sent(&rt),
        [
            (Op::CoreArtifactStat, json!({"artifactId": id})),
            (
                Op::CoreArtifactRange,
                json!({"artifactId": id, "offset": 0, "length": DIFF.len()})
            ),
        ]
    );
    key(&mut rt, Key::Escape);
    assert!(active(&rt.state, crate::state::FIRST).is_none());
    letter(&mut rt, "c");
    assert!(
        active(&rt.state, crate::state::FIRST).is_none(),
        "c no longer opens changes"
    );
    ring_changes(&mut rt, &agent);
    assert_eq!(
        artifact(&rt),
        id,
        "Escape returned the keyboard to the chat"
    );
    assert_eq!(sent(&rt).len(), 3);

    let (mut empty, _) = chat((1200., 900.), None);
    letter(&mut empty, "c");
    assert!(empty.state.windows.first().dialog.is_none());
    assert!(sent(&empty).is_empty());
}

#[test]
fn a_pending_read_says_so_and_failed_changes_can_be_reopened_to_read_again() {
    let (mut rt, agent) = chat((1200., 900.), Some(CHANGES_PAGE));
    ring_changes(&mut rt, &agent);
    let id = artifact(&rt);
    assert!(top_of(&rt, rules::READING).is_some());
    respond(&mut rt, "different-artifact", "");
    assert!(top_of(&rt, "A newer version of this file exists.").is_some());
    key(&mut rt, Key::Escape);
    ring_changes(&mut rt, &agent);
    assert_eq!(sent(&rt).len(), 2);
    respond(&mut rt, &id, "");
    assert!(top_of(&rt, display::NO_FILES).is_some());
}

fn changes(rt: &Runtime<App>) -> &changes_view::View {
    let Body::Changes(view) = &active(&rt.state, crate::state::FIRST)
        .expect("open changes")
        .body
    else {
        panic!("the read must show rows")
    };
    view
}

fn marked(rt: &Runtime<App>, f: usize) -> bool {
    let key = format!("changes-file-{f}");
    rt.elements()
        .iter()
        .any(|el| el.key.as_deref() == Some(&key) && el.border_color == Some(rt.state.palette.rule))
}

fn top_file(rt: &Runtime<App>, f: usize) -> bool {
    let serial = active(&rt.state, crate::state::FIRST).unwrap().serial;
    let Some(head) = rect_of(rt, &format!("changes-head-{serial}-{f}")) else {
        return false;
    };
    let view = rect_of(rt, &format!("changes-scroll-{serial}")).unwrap();
    (head[1] - view[1]).abs() < 2.
}

fn focus(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|el| el.focused)
        .and_then(|el| el.key)
}

// Generated here: enough unchanged lines after each file's changed pair to
// put every file head at the top, including the last one.
fn tall_diff(files: usize, lines: usize) -> String {
    use std::fmt::Write as _;
    let mut diff = String::new();
    for f in 0..files {
        let path = format!("observatory/file-{f}.rs");
        writeln!(diff, "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1,{} +1,{} @@\n-Old path {f}\n+New path {f}", lines + 1, lines + 1).unwrap();
        for line in 0..lines {
            writeln!(diff, " sample {line}").unwrap();
        }
    }
    diff
}

#[test]
fn the_drawn_width_switches_between_pairs_and_one_column_without_losing_the_top_file() {
    let mut rt = opened((1500., 900.), &tall_diff(3, 120));
    assert!(rect_of(&rt, "changes-old-0-0-0").is_some());
    assert!(rect_of(&rt, "changes-new-0-0-0").is_some());
    assert!(top_of(&rt, "Old path 0").is_some());
    assert!(top_of(&rt, "New path 0").is_some());
    assert!(rect_of(&rt, "changes-line-0-0-0").is_none());
    let width = rect_of(&rt, "changes-view").unwrap()[2];
    let at_900 = 1500. + (1170. - width);
    rt.set_viewport((at_900, 900.), 1.);
    rt.frame(0.);
    assert!((rect_of(&rt, "changes-view").unwrap()[2] - 1170.).abs() < 0.01);
    assert!(
        rect_of(&rt, "changes-old-0-0-0").is_some(),
        "at 900 the two sides still fit"
    );
    letter(&mut rt, "n");
    assert!(
        marked(&rt, 1) && top_file(&rt, 1),
        "next file: marked {}, at top {}, focus {:?}",
        marked(&rt, 1),
        top_file(&rt, 1),
        focus(&rt)
    );
    rt.set_viewport((at_900 - 2., 900.), 1.);
    rt.frame(0.);
    assert!(
        rect_of(&rt, "changes-line-1-0-0").is_some(),
        "two points under the breakpoint uses one column immediately"
    );
    assert!(rect_of(&rt, "changes-old-1-0-0").is_none());
    assert!(
        marked(&rt, 1) && top_file(&rt, 1),
        "narrow next file: marked {}, at top {}, focus {:?}",
        marked(&rt, 1),
        top_file(&rt, 1),
        focus(&rt)
    );
    rt.set_viewport((at_900 + 2., 900.), 1.);
    rt.frame(0.);
    assert!(rect_of(&rt, "changes-old-1-0-0").is_some());
    assert!(marked(&rt, 1) && top_file(&rt, 1));
}

#[test]
fn file_keys_mark_and_land_on_core_files_and_arrows_follow_the_top() {
    let mut rt = opened((1100., 850.), &tall_diff(3, 80));
    assert!(marked(&rt, 0) && top_file(&rt, 0));
    letter(&mut rt, "n");
    assert!(
        marked(&rt, 1) && top_file(&rt, 1),
        "next file: marked {}, at top {}, focus {:?}",
        marked(&rt, 1),
        top_file(&rt, 1),
        focus(&rt)
    );
    key(&mut rt, Key::End);
    assert!(marked(&rt, 2) && top_file(&rt, 2));
    letter(&mut rt, "p");
    assert!(marked(&rt, 1) && top_file(&rt, 1));
    key(&mut rt, Key::Up);
    assert!(marked(&rt, 0) && !top_file(&rt, 1));
    key(&mut rt, Key::Down);
    assert!(marked(&rt, 1));
    key(&mut rt, Key::PageUp);
    assert!(marked(&rt, 0));
    key(&mut rt, Key::Home);
    assert!(marked(&rt, 0) && top_file(&rt, 0));
    let file = rect_of(&rt, "changes-file-1").unwrap();
    click(&mut rt, file);
    assert!(marked(&rt, 1) && top_file(&rt, 1));
    letter(&mut rt, "n");
    assert!(marked(&rt, 2) && top_file(&rt, 2));
}

#[test]
fn long_paths_keep_their_end_and_binary_and_rename_show_only_their_notes() {
    let path = "observations/".repeat(16) + "kept-here.rs";
    let rt = opened(
        (760., 900.),
        &DIFF.replace("crates/occipital-lang/src/geometry/layout.rs", &path),
    );
    let list = "changes-file-path-0";
    let node = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(list))
        .unwrap();
    assert!(node.text_cut && node.text.as_deref() == Some(&path));
    let [x, y, w, h] = node.rect;
    assert!(
        rt.text_offset_at(list, x + w / 2., y + h / 2.).unwrap() > path.len() / 2,
        "the hidden part is at the path's start"
    );
    assert!(top_of(&rt, "Renamed, with nothing changed inside.").is_some());
    assert!(top_of(&rt, "A binary file. Its changes aren’t shown.").is_some());
    assert!(rect_of(&rt, "changes-line-1-0-0").is_none());
    assert!(rect_of(&rt, "changes-line-2-0-0").is_none());
}

#[test]
fn a_five_thousand_line_diff_builds_only_nearby_rows_and_reuses_them_at_rest() {
    let mut rt = opened((1300., 900.), &tall_diff(1, 5000));
    // Rune mounts the rows just outside the viewport across several frames.
    // Measure reuse after that initial fill, with room left for it to fail if
    // an unchanged frame builds any of those rows again.
    settle(&mut rt, 8);
    let count = changes(&rt).builds();
    assert!((1..300).contains(&count), "built {count} rows");
    settle(&mut rt, 8);
    assert_eq!(
        changes(&rt).builds(),
        count,
        "unchanged frames built no more diff rows"
    );
}

#[test]
fn an_open_changes_window_requests_no_frames_at_rest() {
    let mut rt = opened((1350., 900.), DIFF);
    settle(&mut rt, 48);
    assert!(
        !rt.frame(1. / 60.),
        "an idle changes reader has no frame due"
    );
}

#[test]
fn kept_rows_document_changes() {
    use crate::screen_tests::kept_rows::measure;

    let mut rt = opened((1500., 900.), &tall_diff(2, 120));
    assert!(top_file(&rt, 0));
    assert!(top_of(&rt, "New path 1").is_none());
    let count = |s: &App| {
        let Body::Changes(view) = &active(s, crate::state::FIRST).unwrap().body else {
            panic!("the read must show rows")
        };
        view.builds()
    };
    let _baseline = measure(&mut rt, "document changes", None, count);
    let before = count(&rt.state);
    letter(&mut rt, "n");
    assert!(count(&rt.state) > before);
    assert!(top_file(&rt, 1));
    assert!(top_of(&rt, "New path 1").is_some());
}
