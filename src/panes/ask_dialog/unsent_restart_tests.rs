//! Window tests of a question about an ask that Agent Coordination didn't
//! take before Alfonso closed: the drafts file holds it, and the next start
//! goes on with it as it stood.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_core::gate::Gate;
use alfonso_core::model::{Source, ThreadEntry};
use alfonso_core::panes::ask_dialog::unsent as rules;
use alfonso_core::wire::asks::{PhotoSend, Refused};
use alfonso_core::wire::snapshot::Update;
use rune::{Env, Key, Runtime};
use serde_json::Value;

use super::answer_tests::{list_asks, press, write};
use super::unsent::{EDIT, LINE, SEND};
use super::*;
use crate::dialog::one_holder::By;
use crate::screen_tests::{click, physical_return, rect_of, settle, top_of};
use crate::state::{FIRST, Options};
use crate::{AskScene, ask_scene};

const WORDS: &str = "Is it the garden page?";
const NEXT: &str = "And at what time?";

type Reply = Result<Option<Vec<ThreadEntry>>, Refused>;

fn no_link() -> Reply {
    Err(rules::no_connection())
}

fn lost() -> Reply {
    Err(Refused {
        maybe_sent: true,
        ..Refused::new("Agent Coordination didn\u{2019}t answer in time.")
    })
}

fn refused() -> Reply {
    Err(Refused {
        answered: true,
        ..Refused::new("This ask does not take photos.")
    })
}

/// A configuration folder that outlasts the app opened on it.
struct Config(PathBuf);

impl Config {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alfonso-unsent-question-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join(alfonso_core::drafts::FILE)
    }

    fn contents(&self) -> Value {
        let bytes = std::fs::read(self.file());
        bytes.map_or(Value::Null, |bytes| serde_json::from_slice(&bytes).unwrap())
    }

    /// The question about ask `id` as the file holds it.
    fn kept(&self, id: &str) -> Value {
        self.contents()[ask_key(id, ASKED)]["asked"].clone()
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What left the app: each request, and how the file held its question at
/// that moment.
type Sent = Rc<RefCell<Vec<(PhotoSend, Value)>>>;

/// How one start of the app differs from another.
#[derive(Clone, Copy, Default)]
struct Start {
    /// A script drives the window.
    looks_only: bool,
    /// The app has a connection to this computer's services.
    connected: bool,
    /// The ask ended while the app was closed.
    ended: bool,
}

/// Starts the app on `config`, with one ask that no dialog shows, and
/// whose tries come back as `replies` says; later ones are held back.
fn start(config: &Config, how: Start, replies: Vec<Reply>) -> (Runtime<App>, Sent, String) {
    let sent = Sent::default();
    let (calls, dir, file) = (sent.clone(), config.0.clone(), config.file());
    let mut replies = replies.into_iter();
    let options = Options {
        sample: true,
        ..Options::default()
    };
    let _ = crate::state::OPTIONS.set(options.clone());
    let mut rt = crate::app()
        .init(move || {
            let mut s = App::with_config(options, Some(&dir), how.looks_only);
            ask_scene(&mut s, AskScene::Plain);
            let Some(Dialog::Ask(shown)) = &*s.windows.first().dialog else {
                panic!("the scene opens an ask")
            };
            let id = shown.id.clone();
            s.close_dialog(FIRST);
            for ask in s.model.asks.iter_mut().filter(|ask| ask.id == id) {
                ask.answer_photos = true;
            }
            if how.ended {
                s.model.asks.retain(|ask| ask.id != id);
            }
            list_asks(&mut s);
            s.model.source = Source::Live;
            s.data.sign_ins_transport_epoch = how.connected.then_some(7);
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(&s));
            if how.looks_only {
                s.windows.first_mut().gate.look_only();
            }
            s.panes.ask_dialog.wire = Some(Box::new(move |_, send| {
                let held = std::fs::read(&file).ok();
                let held = held.and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
                let held = held.unwrap_or_default()[ask_key(&id, ASKED)]["asked"].clone();
                calls.borrow_mut().push((send.clone(), held));
                send.call_started = true;
                replies.next()
            }));
            s
        })
        .headless_runtime((1400., 900.), Env::new(false, 1.));
    settle(&mut rt, 3);
    let id = asked_about(&rt, config);
    (rt, sent, id)
}

/// The scene's ask, which has gone from the list once it ended.
fn asked_about(rt: &Runtime<App>, config: &Config) -> String {
    let kept = config.contents();
    let kept = kept.as_object().into_iter().flatten();
    let mut kept = kept.filter_map(|(key, _)| key.strip_suffix("/question"));
    kept.next().map(str::to_owned).unwrap_or_else(|| {
        let asks = rt.state.model.asks.iter();
        let mut asks = asks.filter(|ask| ask.answer_photos);
        asks.next().expect("the scene's ask").id.clone()
    })
}

fn open_ask(rt: &mut Runtime<App>, id: &str) {
    let id = id.to_owned();
    rt.update(move |s, tx| assert!(super::open(s, By::Press(tx), &id)));
    settle(rt, 3);
}

/// Opens the ask, puts [`WORDS`] and with `photos` two pictures in its
/// question box, and sends them with Return.
fn ask_back(rt: &mut Runtime<App>, id: &str, photos: bool) {
    open_ask(rt, id);
    write(rt, ASKED, WORDS);
    if photos {
        let id = id.to_owned();
        rt.update(move |s, _| super::scenes::stage_question_photos(s, &id));
        settle(rt, 2);
    }
    press(rt, Key::Text("q".into()));
    physical_return(rt);
    settle(rt, 3);
}

/// `seconds` on the window's clock, a quarter second a frame.
fn pass(rt: &mut Runtime<App>, seconds: f64) {
    for _ in 0..(seconds * 4.).round() as usize {
        rt.frame(0.25);
    }
}

fn requests(sent: &Sent) -> Vec<PhotoSend> {
    sent.borrow().iter().map(|(send, _)| send.clone()).collect()
}

/// The question goes out when the connection is back after a restart, once,
/// as the very request of the first press, with nobody opening the ask.
#[test]
fn a_waiting_question_goes_once_after_a_restart_as_the_same_request() {
    let config = Config::new();
    let how = Start {
        connected: true,
        ..Start::default()
    };
    let (mut rt, sent, id) = start(&config, how, vec![no_link()]);
    ask_back(&mut rt, &id, true);
    let first = requests(&sent);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].files.len(), 2);
    assert_eq!(
        sent.borrow()[0].1["state"],
        "sending",
        "the question wasn't in the file before it left"
    );
    write(&mut rt, ASKED, NEXT);
    pass(&mut rt, 1.);
    assert_eq!(config.kept(&id)["state"], "waiting");
    let words = config.contents()[ask_key(&id, ASKED)]["text"].clone();
    assert_eq!(words, format!("{WORDS}\n\n{NEXT}"), "for an older Alfonso");
    drop(rt);

    crate::gate::take_authorized();
    let (mut rt, sent, _) = start(&config, how, vec![Ok(None)]);
    pass(&mut rt, 60.);
    assert_eq!(requests(&sent), first, "not once, or not the same request");
    assert_eq!(sent.borrow()[0].1["state"], "sending");
    assert!(crate::gate::take_authorized().is_empty(), "a new press");
    assert_eq!(config.contents()[ask_key(&id, ASKED)], NEXT);
    assert!(
        !config.0.join("drafts-files").exists(),
        "the photos stayed behind"
    );
    open_ask(&mut rt, &id);
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), NEXT);
    assert!(rect_of(&rt, LINE).is_none());
}

/// While nothing can leave it stands in the thread with its line and its
/// photos, and Edit takes all of it back.
#[test]
fn a_question_that_still_waits_after_a_restart_shows_as_it_did() {
    let config = Config::new();
    let (mut rt, _, id) = start(&config, Start::default(), vec![no_link()]);
    ask_back(&mut rt, &id, true);
    pass(&mut rt, 1.);
    drop(rt);

    let (mut rt, sent, _) = start(&config, Start::default(), vec![no_link()]);
    assert_eq!(requests(&sent).len(), 0, "it didn't wait");
    open_ask(&mut rt, &id);
    let ask = rt.state.model.asks.iter().find(|ask| ask.id == id).unwrap();
    let bubble = parts::bubble_key(ask.thread.len());
    assert!(rect_of(&rt, &bubble).is_some(), "the bubble is gone");
    assert!(rect_of(&rt, "ask-thread-photo-pending-1").is_some());
    let line = "Not sent yet: Alfonso has no connection to CortexKit. It goes out as soon as it \
                can.";
    assert!(top_of(&rt, line).is_some());
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), "");
    pass(&mut rt, 6.);
    assert_eq!(requests(&sent).len(), 1, "it stopped going by itself");

    let edit = rect_of(&rt, EDIT).expect("Edit");
    click(&mut rt, edit);
    pass(&mut rt, 60.);
    assert_eq!(requests(&sent).len(), 1, "it went after it was taken back");
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), WORDS);
    let kept = &rt.state.panes.ask_dialog.kept[&draft_at(&id, ASKED)];
    assert_eq!(kept.staged.len(), 2);
    let restored = &config.contents()[ask_key(&id, ASKED)];
    assert_eq!(restored["text"], WORDS);
    assert!(restored.get("asked").is_none());
    let photos = kept.staged.clone();
    for (index, photo) in photos.iter().enumerate() {
        assert_eq!(restored["files"][index]["name"], photo.name);
        assert_eq!(
            restored["files"][index]["sha256"],
            alfonso_core::wire::upload::sha256(&photo.bytes)
        );
    }
    drop(rt);
    let (mut rt, sent, _) = start(
        &config,
        Start {
            connected: true,
            ..Start::default()
        },
        vec![],
    );
    open_ask(&mut rt, &id);
    pass(&mut rt, 6.);
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), WORDS);
    assert_eq!(
        rt.state.panes.ask_dialog.kept[&draft_at(&id, ASKED)].staged,
        photos
    );
    assert!(requests(&sent).is_empty());
}

/// One that may have arrived, its answer lost or still out when the app
/// ended, and one that was refused wait for the person's own press.
#[test]
fn a_question_that_may_have_arrived_or_was_refused_waits_for_a_press_after_a_restart() {
    for (replies, line, offers) in [
        (vec![lost()], rules::MAY_HAVE_BEEN_SENT, "Send again"),
        (Vec::new(), rules::MAY_HAVE_BEEN_SENT, "Send again"),
        (
            vec![refused()],
            "Not sent: This ask does not take photos.",
            "Try again",
        ),
    ] {
        let config = Config::new();
        let how = Start {
            connected: true,
            ..Start::default()
        };
        let (mut rt, sent, id) = start(&config, how, replies);
        ask_back(&mut rt, &id, false);
        pass(&mut rt, 1.);
        let first = requests(&sent);
        drop(rt);

        let (mut rt, sent, _) = start(&config, how, vec![Ok(None)]);
        rt.update(|s, tx| crate::windows::focus(s, true, tx));
        pass(&mut rt, 60.);
        assert!(requests(&sent).is_empty(), "{offers}: it went by itself");
        open_ask(&mut rt, &id);
        assert!(top_of(&rt, line).is_some(), "{offers}: no line");
        assert!(top_of(&rt, offers).is_some(), "{offers}");
        assert!(rect_of(&rt, EDIT).is_some(), "{offers}: no way back");
        rt.update(|s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        });
        let again = rect_of(&rt, SEND).expect("the button");
        click(&mut rt, again);
        settle(&mut rt, 3);
        assert_eq!(requests(&sent), first, "{offers}: not the same request");
    }
}

/// A window a script drives shows the question and neither sends it nor
/// touches the file.
#[test]
fn a_look_only_window_leaves_a_waiting_question_where_it_is() {
    let config = Config::new();
    let (mut rt, _, id) = start(&config, Start::default(), vec![no_link()]);
    ask_back(&mut rt, &id, false);
    pass(&mut rt, 1.);
    drop(rt);

    let before = std::fs::read(config.file()).unwrap();
    let how = Start {
        looks_only: true,
        connected: true,
        ended: false,
    };
    let (mut rt, sent, _) = start(&config, how, vec![Ok(None)]);
    pass(&mut rt, 60.);
    drop(rt);
    assert!(requests(&sent).is_empty());
    assert_eq!(std::fs::read(config.file()).unwrap(), before);
}

/// The ask ended while the app was closed: nothing goes, and the words are
/// the person's own again.
#[test]
fn a_question_whose_ask_ended_meanwhile_keeps_its_words_and_never_goes() {
    let config = Config::new();
    let (mut rt, _, id) = start(&config, Start::default(), vec![no_link()]);
    ask_back(&mut rt, &id, false);
    pass(&mut rt, 1.);
    drop(rt);

    let how = Start {
        connected: true,
        ended: true,
        looks_only: false,
    };
    let (mut rt, sent, _) = start(&config, how, vec![Ok(None)]);
    pass(&mut rt, 30.);
    assert!(requests(&sent).is_empty());
    assert!(rt.state.panes.ask_dialog.sent_questions.is_empty());
    assert_eq!(config.contents()[ask_key(&id, ASKED)], WORDS);
}

/// This computer's list comes before a paired one's after a start. That the
/// ask isn't in it says nothing about an ask of the other computer.
#[test]
fn a_question_for_a_paired_computer_waits_for_that_computers_list() {
    let config = Config::new();
    let (mut rt, _, id) = start(&config, Start::default(), vec![no_link()]);
    ask_back(&mut rt, &id, false);
    pass(&mut rt, 1.);
    drop(rt);
    let mut file = config.contents();
    file[ask_key(&id, ASKED)]["asked"]["computer"] = "ab12".into();
    std::fs::write(config.file(), serde_json::to_vec(&file).unwrap()).unwrap();

    let how = Start {
        connected: true,
        ended: true,
        looks_only: false,
    };
    let (mut rt, sent, _) = start(&config, how, vec![Ok(None)]);
    pass(&mut rt, 10.);
    assert_eq!(config.kept(&id)["state"], "waiting", "it was given up");
    assert!(requests(&sent).is_empty(), "it went to another computer");

    // That computer's list is here, and the ask isn't in it either.
    rt.update(|s, _| {
        let none = Update::All {
            rows: Vec::new(),
            at: None,
        };
        s.data.asks.apply_there("ab12", none);
    });
    pass(&mut rt, 1.);
    assert_eq!(config.contents()[ask_key(&id, ASKED)], WORDS);
    assert!(requests(&sent).is_empty());
}
