//! A document's own Send once its Fonso has moved. The computer it left
//! knows no such review, so where the Fonso lives is asked before anything
//! is said to be gone. Nothing here reaches a module: stand-ins take the
//! rounds and answer where the Fonso lives.

use alfonso_core::model::Place;
use alfonso_core::wire::asks;
use alfonso_core::wire::notes::Last;
use alfonso_core::wire::snapshot::Update;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::*;
use crate::shown::ShownBy;
use crate::source::connection::testing::LinkControl;
use crate::source::reach::fake::Recorder;
use crate::source::reach::tests::elsewhere;

const BOX: &str = "0123456789abcdef0123456789abcdef";
const GONE: &str = "This review is gone.";

struct Rig {
    rt: Runtime<App>,
    calls: Calls,
    asked: UnboundedReceiver<Vec<(String, String)>>,
    agent: String,
    key: String,
    shed: std::sync::Arc<Recorder>,
    _link: LinkControl,
}

fn unlisted() -> Result<Sent, NotSent> {
    Err(NotSent::NoReview(GONE.into()))
}

impl Rig {
    /// A document of a question this computer lists, with one note sent by
    /// its own Send and answered with no such review.
    fn sent(then: Vec<Result<Sent, NotSent>>) -> Self {
        let mut rt = window_of((1400., 900.));
        let (ask_places, asked) = unbounded_channel();
        let (live, link) = LinkControl::start();
        rt.update(move |s, tx| {
            let id = scenes::ask(s);
            let agent = &s.model.asks.iter().find(|row| row.id == id).unwrap().agent;
            let list = serde_json::json!({"result":[{
                "requestID":id, "question":"Plant peas?", "askedAt":10,
                "askerAgentID":agent, "revision":1,
                "attachments":[{
                    "kind":"file", "artifactId":"art_00000000", "title":"planting-plan.md",
                    "mime":"text/markdown", "sourcePath":"/Work/garden/planting-plan.md"
                }]
            }]});
            let (rows, _) = asks::pending(list.to_string().as_bytes()).unwrap();
            s.data.asks.apply(Update::All { rows, at: None });
            ShownBy::quiet(&mut s.data.places).connect(ask_places);
            crate::panes::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), &id);
            crate::panes::ask_dialog::set_reading(s, Some(0), Some(tx));
            tx.focus(crate::dialog::SURFACE, false);
        });
        settle(&mut rt, 5);
        draft(&mut rt);
        let subject = shown(&rt.state, crate::state::FIRST).unwrap().0;
        let agent = rt.state.data.notes_agent(&subject.subject).unwrap().into();
        let key = subject.key.clone();
        let mut replies = vec![unlisted()];
        replies.extend(then);
        let calls = wire(&mut rt, replies, true);
        rt.update(|s, _| s.documents.notes.hold_lookup = true);
        hit(&mut rt, SEND);
        review_arrives(&mut rt, &key, Ok(Some("review_path".into())));
        rt.update(move |s, _| *s.live = Some(live));
        let rig = Self {
            rt,
            calls,
            asked,
            agent,
            key,
            shed: Recorder::new(),
            _link: link,
        };
        assert_eq!(rig.calls.borrow().len(), 1);
        assert!(rig.last().is_none(), "nothing is said while it asks");
        assert!(sending(&rig.rt.state, &rig.key), "nor can it go twice");
        rig
    }

    fn last(&self) -> Option<&Last> {
        last(&self.rt.state, &self.key)
    }

    /// Where the Fonso lives, as the read just asked for says: at `place`,
    /// or none for a read that failed.
    fn answer(&mut self, place: Option<Place>) {
        let asked = self.asked.try_recv().expect("the Fonso's place is asked");
        let agent = self.agent.clone();
        let shed = self.shed.clone();
        self.rt.update(move |s, _| {
            let links = [("shed".to_owned(), Some(shed.link()))];
            s.data.links.stand_in(&[("shed", BOX)], links);
            s.data.apply_places(asked, place.map(|place| vec![place]));
            s.data.decide_for_test(&agent);
            s.wake_for_poll();
        });
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while self.last().is_none() {
            assert!(
                std::time::Instant::now() < until,
                "no answer about the missing review"
            );
            self.rt.frame(0.);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

#[test]
fn a_moved_fonsos_note_waits_and_the_next_press_sends_it_to_the_new_computer() {
    let mut rig = Rig::sent(vec![taken()]);
    let file = include_str!("../../../../../fixtures/fed-app-reads-v1/review.get.json");
    let mut sample: Value = serde_json::from_str(file).unwrap();
    sample["reply"]["result"]["id"] = "review_path".into();
    sample["reply"]["result"]["agentId"] = rig.agent.clone().into();
    rig.shed
        .reply("review.get", serde_json::to_vec(&sample["reply"]).unwrap());
    let there = elsewhere(&rig.agent, BOX, "Shed");
    rig.answer(Some(there));
    assert_eq!(rig.shed.answered("review.get"), 1);
    assert!(matches!(rig.last(), Some(Last::Refused(line)) if line.contains("has moved to")));
    assert!(held(&rig.rt).round.is_some(), "the request is kept");
    assert_eq!(rig.calls.borrow().len(), 1, "nothing goes by itself");

    hold_rounds(&mut rig.rt.state, true);
    rig.rt.frame(1.);
    hit(&mut rig.rt, SEND);
    let to = sent_to(&rig.rt.state, &rig.key).unwrap();
    assert_eq!(to.fingerprint(), Some("shed"));
    let calls = rig.calls.borrow().clone();
    assert_eq!(calls.len(), 2);
    assert_eq!(params(&calls[0]), params(&calls[1]), "the same request");
    rig.rt.update(|s, _| land_held_rounds(s));
    settle(&mut rig.rt, 3);
    assert!(rig.rt.state.drafts.notes(&rig.key).is_none());
    // The threads are read where the round was taken from now on.
    let data = &rig.rt.state.data;
    assert_eq!(data.review_computer("review_path"), Some("shed"));
}

#[test]
fn a_review_is_gone_only_when_the_computer_its_fonso_lives_on_says_so() {
    let mut rig = Rig::sent(vec![]);
    let here = Place {
        status: "held_here".into(),
        holder_box: None,
        ..elsewhere(&rig.agent, BOX, "Here")
    };
    rig.answer(Some(here));
    assert_eq!(rig.last(), Some(&Last::Refused(GONE.into())));
    assert!(held(&rig.rt).round.is_none());
    assert_eq!(held(&rig.rt).drafts[0].text, "Read this first.");
}

#[test]
fn a_question_about_its_home_without_an_answer_keeps_the_round() {
    let mut rig = Rig::sent(vec![]);
    rig.answer(None);
    assert_eq!(
        rig.last(),
        Some(&Last::Refused(
            "This review may be on another computer now. It can’t be read right now.".into()
        ))
    );
    assert!(held(&rig.rt).round.is_some());
}
