use std::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

use alfonso_core::{
    model::Attached,
    wire::{
        Op,
        artifacts::{self, Address, ReadContent},
    },
};
use rune::Runtime;
use serde_json::json;

use super::{App, rules};
use crate::{
    dialog::one_holder::By,
    panes::ask_dialog,
    screen_tests::{click, rect_of, top_of, window_of},
};

const FIRST: &str = "art_00000000";
const SECOND: &str = "art_00000001";
const REVISED: &str = "art_revised_first";
const SCRIPT: &str = "art_00000008";
const JAVASCRIPT: &[u8] =
    b"const STATE_KEY = 'mail';\nfunction titleFor(address) { return address; }\n";

#[derive(Default)]
pub(super) struct Calls(Vec<(String, Op)>);

impl Calls {
    pub(super) fn read(&mut self, address: &Address) -> Result<ReadContent, String> {
        let id = address.artifact_id();
        let (index, bytes, digest) = match id {
            SCRIPT => (
                0,
                JAVASCRIPT,
                "804b74c1f9b10a518ca6b3a14adba4001a232d46d11a7ca82ddce31ffa7387f1",
            ),
            FIRST => (
                0,
                &b"# First file\n"[..],
                "5e35b8d0c362ecf5f493a90bc5e75e90097724c49fc1d2d23114a1a71b1ad7ef",
            ),
            SECOND => (
                1,
                &b"# Second file\n"[..],
                "bfe73892344961026bdf846fcac5150aaec2d03f9e2260988607c3e8535256e3",
            ),
            REVISED => (
                0,
                &b"# Revised first file\n"[..],
                "3eed95ceb010a825058aca3e8530cc35343fbc46377432e851a763e03fa09179",
            ),
            _ => panic!("unexpected attachment read: {address:?}"),
        };
        let mime = if id == SCRIPT {
            "text/javascript"
        } else {
            "text/markdown"
        };
        let mut read = pin!(artifacts::read_content_with(address, |op, params| {
            assert_eq!(params["index"], index);
            assert_eq!(params["requestID"], "ask_504c414e");
            let reply = match op {
                Op::CoreArtifactStat => serde_json::to_vec(&json!({"result": {
                    "size": bytes.len(), "mime": mime, "sealed": true,
                    "sha256": digest, "artifactId": id
                }}))
                .unwrap(),
                Op::CoreArtifactRange => {
                    assert_eq!(params["offset"], 0);
                    assert_eq!(params["length"], bytes.len());
                    bytes.to_vec()
                }
                other => panic!("unexpected operation: {other:?}"),
            };
            self.0.push((id.to_owned(), op));
            std::future::ready(Ok(reply))
        }));
        match read.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(reply) => reply,
            Poll::Pending => panic!("recorded operations answer immediately"),
        }
    }
}

fn press(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("missing {key}"));
    click(rt, rect);
}

fn wait_for(rt: &mut Runtime<App>, words: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while top_of(rt, words).is_none() {
        assert!(
            Instant::now() < deadline,
            "the reader did not draw {words:?}; operations: {:?}",
            calls(rt)
        );
        rt.frame(0.);
    }
}

fn calls(rt: &Runtime<App>) -> &[(String, Op)] {
    &rt.state.documents.artifact_calls.as_ref().unwrap().0
}

#[test]
fn a_link_to_an_attachment_has_its_name_and_colours_on_the_first_frame() {
    use super::{Body, Document};
    let mut rt = window_of((1250., 850.));
    rt.update(|s, tx| {
        s.documents.artifact_calls = Some(Calls::default());
        super::open(
            s,
            Document::Attachment {
                ask: "ask_504c414e".into(),
                index: 0,
                artifact: SCRIPT.into(),
                title: "flow.js".into(),
                mime: None,
                source_path: Some("/work/example/flow.js".into()),
            },
            Some(tx),
        );
    });
    crate::screen_tests::settle(&mut rt, 5);
    assert_eq!(calls(&rt).len(), 2);
    rt.update(|s, tx| {
        s.model.asks.clear();
        super::open(s, Document::Artifact { id: SCRIPT.into() }, Some(tx));
        let view = super::active(s, crate::state::FIRST).unwrap();
        assert_eq!(view.title, "flow.js");
        assert_eq!(view.mime.as_deref(), Some("text/javascript"));
        assert_eq!(view.stored_path.as_deref(), Some("/work/example/flow.js"));
        assert!(!view.needs_description);
    });
    rt.frame(0.);
    let view = super::active(&rt.state, crate::state::FIRST).unwrap();
    let Body::Source { syntax, lines, .. } = &view.body else {
        panic!("expected source")
    };
    let spans = syntax.get().unwrap().spans(
        &crate::palette::syntax_theme(&rt.state.kit),
        0,
        lines[0].len(),
    );
    assert!(spans.iter().any(|span| span.color.is_some()));
    assert_eq!(calls(&rt).len(), 2);
}

#[test]
fn artifact_file_cache_draws_the_first_attachment_on_the_return_frame_without_reading_it_again() {
    use Op::{CoreArtifactRange, CoreArtifactStat};

    let mut rt = window_of((1728., 1080.));
    rt.update(|s, tx| {
        let id = super::scenes::ask(s);
        let ask = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
        let second = &mut ask.attachments[1];
        second.title = "second.md".into();
        let Attached::File {
            mime, source_path, ..
        } = &mut second.what
        else {
            panic!("expected a file")
        };
        *mime = Some("text/markdown".into());
        *source_path = Some("/Work/garden/second.md".into());
        s.documents.artifact_calls = Some(Calls::default());
        ask_dialog::open(s, By::Itself(s.windows.id_of(tx.window_key())), &id);
    });
    rt.frame(0.);
    let operations = |id: &str| {
        [
            (id.to_owned(), CoreArtifactStat),
            (id.to_owned(), CoreArtifactRange),
        ]
    };

    press(&mut rt, "attachment-0");
    wait_for(&mut rt, "First file");
    assert_eq!(calls(&rt), operations(FIRST));
    press(&mut rt, "next-file");
    wait_for(&mut rt, "Second file");
    let outward = [operations(FIRST), operations(SECOND)].concat();
    assert_eq!(calls(&rt), outward);

    press(&mut rt, "previous-file");
    // The press can be delivered on a later frame. Stop at the first one
    // showing the new selection, without waiting for its file to draw.
    wait_for(&mut rt, "1 of 7");
    let drew_first = top_of(&rt, "First file").is_some();
    let drew_reading = rt.elements().iter().any(|element| {
        element.path.contains("/document-view/")
            && element.text.as_deref() == Some(rules::READING)
            && !element.exiting
    });
    wait_for(&mut rt, "First file");
    assert_eq!(
        calls(&rt),
        outward,
        "stepping back must not send a stat or range"
    );
    assert!(
        drew_first && !drew_reading,
        "the first frame back must draw the file, not Reading… (file: {drew_first}, reading: {drew_reading})"
    );

    rt.update(|s, tx| {
        // The same attachment position now names different bytes.
        let id = "ask_504c414e";
        let ask = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
        let Attached::File { artifact, .. } = &mut ask.attachments[0].what else {
            panic!("expected a file")
        };
        *artifact = REVISED.into();
        ask_dialog::set_reading(s, None, Some(tx));
    });
    rt.frame(0.);
    press(&mut rt, "attachment-0");
    wait_for(&mut rt, "Revised first file");
    assert_eq!(&calls(&rt)[outward.len()..], operations(REVISED));
}
