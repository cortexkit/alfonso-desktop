use std::{
    future::Future,
    pin::pin,
    sync::Arc,
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

use alfonso_core::{
    history::Shown,
    wire::{
        artifacts,
        asks::{self, Pending},
        snapshot::Update,
    },
};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{
    super::{Content, active},
    *,
};
use crate::{
    dialog::one_holder::By,
    panes::ask_dialog::{self, proposal},
    screen_tests::{click, rect_of, top_of, window_of},
    source::{Live, reach::fake::Recorder},
};

const HERE: &str = "local-computer";
const PAIRED: &str = "filing-computer";
const ASK: &str = "ask-reviewed-persona";
const ARTIFACT: &str = "art-reviewed-persona";
const DECOY: &str = "art-local-decoy";
const STAT: &str = "artifact.stat";
const RANGE: &str = "artifact.read_range";
const MARKDOWN: &str = "# Reviewed on the filing computer\n";
const LOCAL: &str = "# Wrong bytes from this computer\n";
const FRESH: &str = "# The newly opened reader\n";
const TIMEOUT: Duration = Duration::from_secs(5);

fn file(artifact: &str, mime: &str) -> Value {
    json!({"kind": "file", "artifactId": artifact, "title": "persona.md", "mime": mime})
}

fn pending(attachments: Vec<Value>, revision: u64) -> Pending {
    let response = json!({"result": [{
        "requestID": ASK, "askedAt": 10, "askerAgentID": "head-on-filing-computer",
        "question": "Hire a new Fonso?", "revision": revision, "attachments": attachments,
        "hireDecision": {"action": "hire", "name": "Triage", "harness": "opencode2",
            "persona": {"compose": {"title": "Triage notes"}}}
    }]});
    let (mut rows, _) = asks::pending(response.to_string().as_bytes()).unwrap();
    rows.pop().expect("the synthetic proposal row")
}

fn update(row: Pending) -> Update<Pending> {
    Update::All {
        rows: vec![row],
        at: None,
    }
}

fn listing(s: &mut App, row: Pending) {
    s.data.asks.apply_there(PAIRED, update(row));
    proposal::full_listing(&mut s.data, Some(PAIRED));
}

fn bind(s: &mut App, recorder: Option<&Arc<Recorder>>) {
    s.data.links.stand_in(
        &[(PAIRED, "filing-box")],
        [(PAIRED.into(), recorder.map(Recorder::link))],
    );
    s.data
        .computer_bindings
        .resolve(recorder.into_iter().map(|r| (PAIRED.into(), r.link())));
}

fn ask_params(artifact: &str) -> Value {
    json!({"requestID": ASK, "artifactId": artifact})
}

fn stat(artifact: &str, mime: &str, text: &str) -> Vec<u8> {
    let digest = match text {
        MARKDOWN => "67af9ca373143ee71b97a01066bce384e9203d05a003d4a6adb479edd45c572f",
        LOCAL => "571be20ad8f5dc5358ef7ee258c1f2bf9befbfc39b129a9dea73203140df63b3",
        FRESH => "b0a3050ae42ee15effaa6c58210d4e7139d46293e1b4f2826c2987110c32d47f",
        _ => panic!("no seal for this synthetic file"),
    };
    serde_json::to_vec(&json!({"result": {
        "artifactId": artifact, "mime": mime, "sealed": true, "size": text.len(),
        "sha256": digest
    }}))
    .unwrap()
}

fn replies(on: &Recorder, artifact: &str, mime: &str, text: &str) {
    on.reply_when(STAT, ask_params(artifact), stat(artifact, mime, text));
    on.reply_when(RANGE, ask_params(artifact), text.as_bytes());
}

fn calls(on: &Recorder) -> Vec<(String, Value)> {
    on.asked()
        .into_iter()
        .filter(|a| a.method.starts_with("artifact."))
        .map(|a| (a.method, a.params))
        .collect()
}

fn assert_read(on: &Recorder, artifact: &str, text: &str) {
    let exact = ask_params(artifact);
    let mut range = exact.clone();
    range["offset"] = json!(0);
    range["length"] = json!(text.len());
    assert_eq!(
        calls(on),
        [(STAT.to_owned(), exact), (RANGE.to_owned(), range)]
    );
}

struct Setup {
    rt: Runtime<App>,
    here: Arc<Recorder>,
    far: Arc<Recorder>,
}

impl Setup {
    fn new(files: Vec<Value>) -> Self {
        let mut rt = window_of((1400., 1000.));
        let here = Recorder::new();
        let far = Recorder::new();
        let live = Live::for_avatar_benchmark(Arc::new(|| {}));
        live.stand_in_here(here.conn(HERE));
        rt.update(|s, _| {
            *s.live = Some(live);
            bind(s, Some(&far));
            listing(s, pending(files, 1));
            s.model.asks = crate::source::model(&s.data, s.model.now).asks;
            let which = s.windows.first_id();
            assert!(ask_dialog::open(s, By::Itself(which), ASK));
        });
        rt.frame(0.);
        assert!(
            rect_of(&rt, proposal::DECLINE).is_some(),
            "current paired review"
        );
        Self { rt, here, far }
    }

    fn one() -> Self {
        Self::new(vec![file(ARTIFACT, "text/markdown")])
    }

    fn press(&mut self, control: &str) {
        let rect = rect_of(&self.rt, control).unwrap_or_else(|| panic!("missing {control}"));
        click(&mut self.rt, rect);
    }

    #[track_caller]
    fn until(&mut self, why: &str, done: impl Fn(&Runtime<App>, &Recorder) -> bool) {
        let deadline = Instant::now() + TIMEOUT;
        while !done(&self.rt, &self.far) {
            assert!(
                Instant::now() < deadline,
                "{why}; paired calls: {:?}",
                calls(&self.far)
            );
            self.rt.frame(0.);
            std::thread::yield_now();
        }
    }

    fn words(&mut self, words: &str) {
        self.until(words, |rt, _| top_of(rt, words).is_some());
    }

    fn no_local_read(&self) {
        assert!(calls(&self.here).is_empty());
        assert!(
            self.rt.state.documents.reads.is_empty(),
            "the floating reader must not dispatch"
        );
    }
}

fn warm_cache(s: &mut App) {
    let address = Address::Artifact(ARTIFACT.into());
    let mut read = pin!(artifacts::read_content_with(&address, |op, _| {
        std::future::ready(Ok(if op.name() == STAT {
            stat(ARTIFACT, "text/markdown", LOCAL)
        } else {
            LOCAL.as_bytes().to_vec()
        }))
    }));
    let Poll::Ready(Ok(read)) = read.as_mut().poll(&mut Context::from_waker(Waker::noop())) else {
        panic!("the synthetic cache read answers immediately");
    };
    assert!(read.verified());
    s.data.keep_document_content(&read, None);
}

#[test]
fn paired_persona_ignores_a_same_id_local_ask_and_a_warm_cache() {
    let mut setup = Setup::new(vec![
        file(ARTIFACT, "text/markdown"),
        file(DECOY, "text/plain"),
    ]);
    replies(&setup.far, ARTIFACT, "text/markdown", MARKDOWN);
    replies(&setup.here, ARTIFACT, "text/markdown", LOCAL);
    setup.rt.update(|s, tx| {
        // This computer reuses both ids, but they name a different file here.
        let mut local_file = file(ARTIFACT, "text/markdown");
        local_file["title"] = json!("local-decoy.md");
        let decoy = pending(vec![local_file], 10);
        s.model.asks.retain(|ask| ask.id != ASK);
        s.model.asks.push(decoy.ask.clone());
        s.data.apply_asks(update(decoy));
        warm_cache(s);
        ask_dialog::set_reading(s, Some(0), Some(tx));
        assert!(
            active(s, tx.window_key()).is_none(),
            "history cannot start a floating read"
        );
    });
    setup.press(proposal::READ);
    setup.until(
        "the filing computer's Markdown, never the cached local bytes",
        |rt, _| {
            assert!(
                top_of(rt, "Wrong bytes from this computer").is_none(),
                "the reviewed persona displayed unscoped cached Markdown"
            );
            top_of(rt, "Reviewed on the filing computer").is_some()
        },
    );
    assert_read(&setup.far, ARTIFACT, MARKDOWN);
    setup.no_local_read();
    setup.rt.key(KeyEvent {
        key: Key::Command('f'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    setup.until("the paired Markdown's Find field", |rt, _| {
        rect_of(rt, "document-find").is_some()
    });
    setup.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    setup.until("Escape closes Find without closing the reader", |rt, _| {
        rect_of(rt, "document-find").is_none() && rect_of(rt, "close-attachment").is_some()
    });
    for unsupported in [
        "previous-file",
        "next-file",
        "reader-as-it-was",
        "reader-copy-path",
    ] {
        assert!(
            rect_of(&setup.rt, unsupported).is_none(),
            "unexpected {unsupported}"
        );
    }
    setup.rt.update(|s, tx| {
        let which = s.windows.id_of(tx.window_key());
        let Some(Dialog::Ask(ask)) = s.windows.get(which).dialog.as_ref() else {
            panic!("the ask")
        };
        assert!(matches!(
            ask.reading(),
            Some(Shown::Ask { reading: None, .. })
        ));
        let serial = active(s, which).unwrap().serial;
        // A queued request to show another version must leave this reader alone.
        super::super::select(
            s,
            which,
            Document::Artifact { id: DECOY.into() },
            Some(DECOY.into()),
        );
        ask_dialog::set_reading(s, Some(1), Some(tx));
        super::super::outside::file(s, rules::FileCommand::OpenIn, None, tx);
        assert_eq!(active(s, which).unwrap().serial, serial);
        assert!(s.windows.get(which).menu.is_none());
        let Content::Bytes { bytes, .. } = s.data.artifacts.content.get(ARTIFACT).unwrap() else {
            panic!("the local cache entry is untouched");
        };
        assert_eq!(bytes.as_slice(), LOCAL.as_bytes());
    });
    setup.press("close-attachment");
    setup.until("Details closes the reader, not the proposal", |rt, _| {
        rect_of(rt, proposal::READ).is_some() && rect_of(rt, "close-attachment").is_none()
    });
}

#[test]
fn paired_persona_requires_one_markdown_file_not_a_link_or_an_ambiguous_choice() {
    for files in [
        vec![json!({"kind": "link", "title": "persona.md", "url": "https://example.test/"})],
        vec![file(ARTIFACT, "text/plain")],
        vec![
            file(ARTIFACT, "text/markdown"),
            file(DECOY, "text/markdown"),
        ],
    ] {
        let mut setup = Setup::new(files);
        assert!(rect_of(&setup.rt, proposal::READ).is_none());
        setup
            .rt
            .update(|s, tx| ask_dialog::set_reading(s, Some(0), Some(tx)));
        assert!(active(&setup.rt.state, setup.rt.state.windows.first_id()).is_none());
        assert!(calls(&setup.far).is_empty());
        setup.no_local_read();
    }
}

#[test]
fn paired_persona_wrong_artifact_and_read_failure_never_fall_back() {
    for wrong_file in [true, false] {
        let mut setup = Setup::one();
        let params = ask_params(ARTIFACT);
        let words = if wrong_file {
            setup
                .far
                .reply_when(STAT, params.clone(), stat(DECOY, "text/markdown", LOCAL));
            "A newer version of this file exists."
        } else {
            setup.far.refuse_when(
                STAT,
                params.clone(),
                br#"{"code":"access_denied","message":"not shared"}"#,
            );
            artifacts::READ_DENIED
        };
        replies(&setup.here, ARTIFACT, "text/markdown", LOCAL);
        setup.rt.update(|s, _| warm_cache(s));
        setup.press(proposal::READ);
        setup.words(words);
        assert_eq!(calls(&setup.far), [(STAT.to_owned(), params)]);
        assert!(top_of(&setup.rt, "Wrong bytes from this computer").is_none());
        setup.no_local_read();
    }
}

#[test]
fn paired_persona_never_dispatches_after_its_binding_is_lost() {
    let mut setup = Setup::one();
    replies(&setup.far, ARTIFACT, "text/markdown", MARKDOWN);
    setup.rt.update(|s, tx| {
        let which = s.windows.id_of(tx.window_key());
        let place = s.data.ask_place(ASK);
        let Some(Dialog::Ask(ask)) = s.windows.get(which).dialog.as_ref() else {
            panic!("the ask")
        };
        let opening = proposal::proposal_opening(ask).unwrap().to_owned();
        let row = &s.data.asks.listed_on(Some(PAIRED), ASK).unwrap().ask;
        let document = rules::attachment_at(row, 0).unwrap();
        let mut view =
            Opened::new_paired(s, document.clone(), place.clone(), opening.clone()).unwrap();
        view.screen.get_mut().visible = true;
        let Some(Dialog::Ask(ask)) = s.windows.get_mut(which).dialog.as_mut() else {
            panic!("the ask")
        };
        ask.document = Some(view);
        bind(s, None);
        assert!(
            Opened::new_paired(s, document, place, opening).is_none(),
            "creation rejects a dead link"
        );
        super::super::poll(s, tx);
        assert!(
            matches!(&active(s, which).unwrap().body, Body::Say(words, false) if words == REOPEN)
        );
    });
    assert!(calls(&setup.far).is_empty());
    setup.no_local_read();
}

#[test]
fn paired_persona_drops_a_completed_read_after_same_fingerprint_repair() {
    let mut setup = Setup::one();
    replies(&setup.far, ARTIFACT, "text/markdown", MARKDOWN);
    let resume = setup.far.pause_reply(RANGE);
    setup.press(proposal::READ);
    setup.until("the original range in flight", |_, far| {
        calls(far).len() == 2
    });

    let replacement = Recorder::new();
    replies(&replacement, ARTIFACT, "text/markdown", LOCAL);
    setup.rt.update(|s, tx| {
        let which = s.windows.id_of(tx.window_key());
        let old = s.data.ask_place(ASK);
        let view = active_mut(&mut s.windows.get_mut(which).dialog).unwrap();
        resume.send(()).unwrap();
        // Hold the ready reply at the window boundary so the binding changes
        // after transfer, but before the window takes the result.
        let reply = view.pending.take().unwrap().recv_timeout(TIMEOUT).unwrap();
        assert!(matches!(
            reply.value.preview(),
            Reply::Stored(_, Content::Bytes { .. })
        ));
        let (send, receive) = std::sync::mpsc::channel();
        send.send(reply).ok().unwrap();
        view.pending = Some(receive);
        bind(s, Some(&replacement));
        assert_ne!(s.data.ask_place(ASK), old);
        listing(s, pending(vec![file(ARTIFACT, "text/markdown")], 1));
        super::super::poll(s, tx);
        let view = active(s, which).unwrap();
        assert!(view.pending.is_none());
        assert!(matches!(&view.body, Body::Say(words, false) if words == REOPEN));
        super::super::retry(s, tx);
    });
    setup.words(REOPEN);
    assert_read(&setup.far, ARTIFACT, MARKDOWN);
    assert!(calls(&replacement).is_empty());
    assert!(
        setup
            .rt
            .state
            .data
            .artifacts
            .content
            .get(ARTIFACT)
            .is_none()
    );
    setup.no_local_read();
}

#[test]
fn paired_persona_drops_late_bytes_after_a_proposal_or_its_file_is_replaced() {
    for (replacement, revision) in [(ARTIFACT, 2), (DECOY, 1)] {
        let mut setup = Setup::one();
        replies(&setup.far, ARTIFACT, "text/markdown", MARKDOWN);
        let resume = setup.far.pause_reply(RANGE);
        setup.press(proposal::READ);
        setup.until("the original range in flight", |_, far| {
            calls(far).len() == 2
        });
        setup.rt.update(|s, _| {
            listing(
                s,
                pending(vec![file(replacement, "text/markdown")], revision),
            )
        });
        setup.words(REOPEN);
        resume.send(()).unwrap();
        setup.until("the discarded range answered", |_, far| {
            far.answered(RANGE) == 1
        });
        // Even a listing of the original file cannot restart an invalidated opening.
        setup.rt.update(|s, tx| {
            listing(s, pending(vec![file(ARTIFACT, "text/markdown")], 1));
            super::super::retry(s, tx);
        });
        setup.rt.frame(0.);
        assert!(top_of(&setup.rt, REOPEN).is_some());
        assert!(top_of(&setup.rt, "Reviewed on the filing computer").is_none());
        assert!(
            setup
                .rt
                .state
                .data
                .artifacts
                .content
                .get(ARTIFACT)
                .is_none()
        );
        assert_read(&setup.far, ARTIFACT, MARKDOWN);
        setup.no_local_read();
    }
}

#[test]
fn paired_persona_close_and_reopen_owns_a_new_read_even_with_an_old_range_in_flight() {
    let mut setup = Setup::one();
    replies(&setup.far, ARTIFACT, "text/markdown", MARKDOWN);
    let resume = setup.far.pause_reply(RANGE);
    setup.press(proposal::READ);
    setup.until("the original range in flight", |_, far| {
        calls(far).len() == 2
    });
    setup.press("close-attachment");
    setup.until("the reader closed", |rt, _| {
        active(&rt.state, rt.state.windows.first_id()).is_none()
    });

    setup.far.replace_reply_when(
        STAT,
        ask_params(ARTIFACT),
        &stat(ARTIFACT, "text/markdown", FRESH),
    );
    setup
        .far
        .replace_reply_when(RANGE, ask_params(ARTIFACT), FRESH.as_bytes());
    setup.press(proposal::READ);
    setup.words("The newly opened reader");
    resume.send(()).unwrap();
    setup.until("the first opening's late range answered", |_, far| {
        far.answered(RANGE) == 2
    });
    setup.rt.frame(0.);
    assert!(top_of(&setup.rt, "The newly opened reader").is_some());
    assert!(top_of(&setup.rt, "Reviewed on the filing computer").is_none());
    assert!(
        setup
            .rt
            .state
            .data
            .artifacts
            .content
            .get(ARTIFACT)
            .is_none()
    );
    assert_eq!(calls(&setup.far).len(), 4);
    setup.no_local_read();
}

#[test]
fn paired_persona_retry_rechecks_the_original_binding_before_dispatch() {
    for current in [true, false] {
        let mut setup = Setup::one();
        setup.far.refuse_when(
            STAT,
            ask_params(ARTIFACT),
            br#"{"code":"access_denied","message":"not shared"}"#,
        );
        setup.press(proposal::READ);
        setup.words(artifacts::READ_DENIED);
        setup.far.replace_reply_when(
            STAT,
            ask_params(ARTIFACT),
            &stat(ARTIFACT, "text/markdown", MARKDOWN),
        );
        setup
            .far
            .reply_when(RANGE, ask_params(ARTIFACT), MARKDOWN.as_bytes());
        if current {
            setup.press("reader-retry");
            setup.words("Reviewed on the filing computer");
            assert_eq!(calls(&setup.far).len(), 3);
        } else {
            let replacement = Recorder::new();
            replies(&replacement, ARTIFACT, "text/markdown", LOCAL);
            setup.rt.update(|s, tx| {
                bind(s, Some(&replacement));
                super::super::retry(s, tx);
                assert!(matches!(&active(s, tx.window_key()).unwrap().body, Body::Say(words, false) if words == REOPEN));
            });
            setup.words(REOPEN);
            assert_eq!(calls(&setup.far).len(), 1);
            assert!(calls(&replacement).is_empty());
        }
        setup.no_local_read();
    }
}
