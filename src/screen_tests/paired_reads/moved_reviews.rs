//! A review is read where its Fonso lives. The list can go on naming the
//! computer the Fonso left, which then knows no such review; the app asks
//! where the Fonso lives now before it says that the review is gone.

use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::remote_panes::{fed, group, lists_artifacts};
use super::*;
use crate::shown::ShownBy;

/// The recorded review, as both the list and the read of it name it.
const REVIEW: &str = "<review-id>";
const NOTE: &str = "Check this change before shipping.";
const GONE: &str = "This review is gone.";

fn recorded(agent: &str) -> Vec<u8> {
    let file = include_str!("../../../fixtures/fed-app-reads-v1/review.get.json");
    bytes(&fed(file, agent, "art_workshop"))
}

/// Prefrontal's recorded refusal of a review it doesn't have.
fn unknown() -> Vec<u8> {
    let file = include_str!("../../../fixtures/reviews-v1/moved-refusal.json");
    bytes(&json_of(file)["error"])
}

fn asked_for_review(recorder: &Recorder) -> usize {
    let asked = recorder.asked();
    asked
        .iter()
        .filter(|asked| asked.method == "review.get")
        .count()
}

pub(super) type Questions = UnboundedReceiver<Vec<(String, String)>>;

/// A window on the review that Workshop lists and no longer has. Shed has it
/// when `on_shed` says so.
fn window(on_shed: bool) -> (Paired, Arc<Recorder>, Arc<Recorder>, Questions) {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    lists_artifacts(&workshop, &agent, "art_workshop");
    workshop.refuse_when("review.get", json!({}), &unknown());
    let shed = computer(&[]);
    if on_shed {
        shed.reply("review.get", recorded(&agent));
    } else {
        shed.refuse_when("review.get", json!({}), &unknown());
    }
    let (ask, questions) = unbounded_channel();
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[
                (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
                (SHED, SHED_BOX, Some(&shed)),
            ],
            (WORKSHOP_BOX, "Workshop"),
        );
        ShownBy::quiet(&mut s.data.places).connect(ask);
        s.show_page("Focus");
        s.show_alone(agent.to_owned());
        s.set_shown_root(group(agent));
    });
    let key = agent.clone();
    w.until("the review in the list", |rt| {
        crate::panes::artifacts::held(&rt.state, &key)
            .is_some_and(|list| list.rows.iter().any(|row| row.id == REVIEW))
    });
    w.rt.update(move |s, _| {
        s.windows.first_mut().panes.artifacts.pick(&agent, REVIEW);
    });
    w.until("the read at Workshop", |_| asked_for_review(&workshop) > 0);
    (w, workshop, shed, questions)
}

/// Answers every question where a Fonso lives until `ready`: the focused one
/// at the box `at`, or with no answer at all.
pub(super) fn answer_until(
    w: &mut Paired,
    questions: &mut Questions,
    at: Option<(&'static str, &'static str)>,
    what: &str,
    ready: impl Fn(&Runtime<App>) -> bool,
) {
    let agent = w.agent.clone();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready(&w.rt) {
        assert!(Instant::now() < deadline, "never saw {what}");
        while let Ok(asked) = questions.try_recv() {
            let agent = agent.clone();
            w.rt.update(move |s, _| {
                let rows = at.map(|(box_id, name)| {
                    vec![crate::source::reach::tests::elsewhere(&agent, box_id, name)]
                });
                if s.data.apply_places(asked, rows) {
                    s.data.refresh_holder(&agent);
                }
            });
        }
        w.rt.frame(0.);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn failed(rt: &Runtime<App>) -> Option<&str> {
    rt.state.data.reviews.by_id.get(REVIEW)?.failed.as_deref()
}

#[test]
fn a_moved_fonsos_threads_are_read_on_the_computer_it_lives_on() {
    let (mut w, workshop, shed, mut questions) = window(true);
    w.idle();
    assert_eq!(failed(&w.rt), None, "nothing is said to be gone yet");
    assert_eq!(asked_for_review(&shed), 0);
    let there = Some((SHED_BOX, "Shed"));
    answer_until(&mut w, &mut questions, there, "the thread", |rt| {
        let held = rt.state.data.reviews.by_id.get(REVIEW);
        held.and_then(|held| held.detail.as_ref())
            .is_some_and(|detail| detail.notes[0].text == NOTE)
    });
    assert_eq!(failed(&w.rt), None);
    // Workshop's list still names the review; it is read at Shed from now on.
    assert_eq!(w.rt.state.data.artifact_computer(REVIEW), Some(WORKSHOP));
    assert_eq!(w.rt.state.data.review_computer(REVIEW), Some(SHED));
    assert_eq!(asked_for_review(&workshop), 1);
}

#[test]
fn a_review_the_new_computer_does_not_know_either_is_gone() {
    let (mut w, _, shed, mut questions) = window(false);
    let there = Some((SHED_BOX, "Shed"));
    answer_until(&mut w, &mut questions, there, "its end", |rt| {
        failed(rt).is_some()
    });
    assert_eq!(failed(&w.rt), Some(GONE));
    assert_eq!(asked_for_review(&shed), 1);
}

#[test]
fn a_review_is_not_called_gone_while_nobody_knows_where_its_fonso_lives() {
    let (mut w, _, shed, mut questions) = window(true);
    answer_until(&mut w, &mut questions, None, "why it isn't shown", |rt| {
        failed(rt).is_some()
    });
    assert_eq!(
        failed(&w.rt),
        Some("This review may be on another computer now. It can’t be read right now.")
    );
    assert_eq!(asked_for_review(&shed), 0);
}
