//! The views that word a Fonso's calls, read over a recording computer: a read
//! that fails is made again, and so is one whose view was let go.

use alfonso_core::wire::Link;
use alfonso_core::wire::conn::PairedError;
use serde_json::json;

use super::*;
use crate::chat::files::Files;
use crate::shown::Shown;
use crate::source::connection::testing::LinkControl;
use crate::source::reach::fake::Recorder;

const VIEWS: &str = "display.views";
const PIN: &str = "tp1:command:2fe5d5329a9a05fcd36f6fbb1182b95b3d58b2a084c0b986bea180654c1fe905:1";

struct World {
    live: Live,
    data: Data,
    files: Shown<Files>,
    here: Arc<Recorder>,
    lines: Vec<(Key, Vec<Arc<Pinned>>)>,
    _link: LinkControl,
}

impl World {
    /// A window whose chat shows one call, of the view `pin`.
    fn with(pin: &str) -> Self {
        let (live, link) = LinkControl::start();
        let here = Recorder::new();
        live.stand_in_here(here.conn("this-computer"));
        let call = Pinned {
            tool: "command".into(),
            key: "ck".into(),
            pin: pin.into(),
        };
        let chat = ("broca".into(), "alfonso:head".into());
        Self {
            live,
            data: Data::new(Link::Connecting),
            files: Shown::default(),
            here,
            lines: vec![(chat, vec![Arc::new(call)])],
            _link: link,
        }
    }

    fn poll(&mut self) {
        self.live.take(&mut self.data, &mut self.files);
        self.live.read_call_views(&mut self.data, &self.lines);
    }

    fn asked(&self) -> usize {
        let asked = self.here.asked();
        asked.iter().filter(|asked| asked.method == VIEWS).count()
    }

    fn words(&self) -> &ChatWords {
        &self.data.call_words.chats[&self.lines[0].0]
    }

    #[track_caller]
    fn until(&mut self, what: &str, ready: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ready(self) {
            assert!(Instant::now() < deadline, "never saw {what}");
            std::thread::sleep(Duration::from_millis(2));
            self.poll();
        }
    }

    /// Polls for a while, and gives how often the view was asked for by then.
    fn settles(&mut self) -> usize {
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(2));
            self.poll();
        }
        self.asked()
    }

    fn pause_is_over(&mut self) {
        let words = self.data.call_words.chats.get_mut(&self.lines[0].0);
        let again = &mut words.unwrap().again;
        again
            .values_mut()
            .for_each(|again| again.at = Instant::now());
    }
}

#[test]
fn a_view_is_read_again_after_a_failure_and_after_it_was_let_go() {
    let mut world = World::with(PIN);
    let restarts = PairedError::Refused {
        code: "module_reloading".into(),
        message: "Chat Views restarts".into(),
        detail: None,
    };
    world.here.answer_when(VIEWS, json!({}), Err(restarts));
    world.poll();
    world.until("the failure", |world| !world.words().again.is_empty());
    assert_eq!(world.settles(), 1, "not in each poll");
    assert_eq!(world.words().again[PIN].pause, PAUSE);
    world.pause_is_over();
    world.until("the second failure", |world| {
        world.words().again[PIN].pause == 2 * PAUSE
    });
    assert_eq!(world.settles(), 2);

    let views = include_bytes!("../../../fixtures/phone-reader-view-summary-v1/02-views.json");
    let views = Ok(views.to_vec());
    world.here.replace_answer(VIEWS, json!({}), views);
    world.pause_is_over();
    let holds = |world: &World| {
        let held = world.data.call_cache.summary(&world.lines[0].0, PIN);
        held.is_some_and(|(_, summary)| summary.is_some())
    };
    world.until("the view", holds);
    assert!(world.words().again.is_empty());
    assert_eq!(world.settles(), 3, "one that is held isn't asked for");

    // Large outputs of opened calls can crowd a view out of the cache.
    let chat = world.lines[0].0.clone();
    world.data.call_cache.forget(&chat);
    world.until("the view once more", holds);
    assert_eq!(world.settles(), 4);
}

#[test]
fn a_view_that_the_answer_doesnt_have_is_asked_for_once() {
    let mut world = World::with("tp1:gone:1");
    let none = br#"{"result":{"views":{}}}"#;
    world.here.reply(VIEWS, none.to_vec());
    world.poll();
    world.until("the answer", |world| world.here.answered(VIEWS) == 1);
    assert_eq!(world.settles(), 1);
}
