//! Window tests of an approval card's temporary preview, with Approvals
//! replaced by a wire that records each open and answer and replies with
//! Cingulate's `transient-preview-v1` samples, the local desktop's and the
//! paired desktop's exactly as recorded. Only the card's times are moved to
//! the window's clock, which no request carries.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::panes::ask_dialog::approval::preview as texts;
use alfonso_core::wire::Op;
use alfonso_core::wire::consent::transient_preview::{OpenFailed, Refusal, Reply, opened as read};
use alfonso_core::wire::consent::{self, AnswerDelivery, AnswerRequest, Card, Update};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::Value;

use super::approval_view::{preview as drawn, rows};
use super::preview::{Call, OpenReply};
use super::*;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::shown::Shown;
use crate::source::ApprovalReply;

const LOCAL: &str = "local-desktop.json";
const PAIRED: &str = "paired-desktop.json";
const SEND: &str = "once/local-desktop.json";
const REMOTE_SEND: &str = "once/paired-desktop.json";
/// The paired computer the paired sample's card waits on.
const THERE: &str = "paired-desktop-fingerprint";

#[test]
fn the_preview_note_is_drawn_above_the_filed_text_in_the_readers_language() {
    use sentences::Language;

    const NOTE: &str =
        "Los caracteres que no se ven se muestran como códigos, por ejemplo \\u202e.";
    let mut samples: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/plexus-0.1.23-pretag/card-words-v1/cards.json"
    ))
    .unwrap();
    let mut served = samples["filings"]["email-lasting"].take();
    served["elicitationId"] = "preview-note".into();
    served["state"] = "pending".into();
    served["requesterLabel"] = "reserved:plexus".into();
    served["transientPreview"] = serde_json::json!({"label": "Email"});
    served.as_object_mut().unwrap().remove("transient_preview");
    let card = consent::card(&served).unwrap();
    assert!(texts::notes(&card, Language::English).is_empty());
    served["words"]
        .as_object_mut()
        .unwrap()
        .remove("preview_notes");
    assert_eq!(card, consent::card(&served).unwrap());

    let app = App::with_config(
        crate::Options {
            sample: true,
            ..Default::default()
        },
        None,
        false,
    );
    let mut rt = Runtime::new(
        (app, card),
        |(s, card), _| {
            rune::col()
                .children(drawn::notes(s, card, Language::Spanish))
                .child(rune::text("Email body").key("test-preview-body"))
        },
        (720., 300.),
        rune::Env::new(false, 1.),
    );
    rt.frame(0.05);
    let elements = rt.elements();
    let note = elements
        .iter()
        .find(|el| el.text.as_deref() == Some(NOTE))
        .unwrap();
    let body = elements
        .iter()
        .find(|el| el.key.as_deref() == Some("test-preview-body"))
        .unwrap();
    assert!(note.rect[1] < body.rect[1]);
}

fn sample(name: &str) -> Value {
    if let Some((version, route)) = name
        .strip_prefix("apple/")
        .map(|route| ("v1", route))
        .or_else(|| name.strip_prefix("cedar/").map(|route| ("v1.1", route)))
    {
        let load = |file: &str| {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("fixtures/apple-mail-send-card-served-{version}"))
                .join(file);
            serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap()
        };
        let get = load(&format!("{route}-desktop-get.json"));
        assert_eq!(get["route"], format!("{route}_desktop"));
        // The recorded challenge and answer are the phone's. Replay that
        // exchange only against the very same pending card on Desktop.
        assert_eq!(get["reply"], load("phone-get.json")["reply"]);
        return serde_json::json!({
            "get": get,
            "preview_open": load("phone-preview-open.json"),
            "approve": load("phone-answer.json"),
        });
    }
    if let Some(name) = name.strip_prefix("once/") {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures/transient-preview-once-v1")
            .join(name);
        return serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap()["new_reader"].take();
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/transient-preview-v1")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// The card sample `name` lists, filed at `now` with a minute to answer.
fn listed(name: &str, now: i64) -> Card {
    let mut card = consent::card(&sample(name)["get"]["reply"]["result"]).unwrap();
    card.created_at = now;
    card.expires_at = Some(now + 60_000);
    card
}

/// Sample `name`'s reply to the open of card `id`.
fn reply(name: &str, id: &str) -> Reply {
    read(
        id,
        &serde_json::to_vec(&sample(name)["preview_open"]["reply"]).unwrap(),
    )
    .unwrap()
}

/// The text sample `name` opens.
fn text_of(name: &str) -> String {
    sample(name)["preview_open"]["reply"]["result"]["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The request sample `name` sends as its step `step`.
fn sent_by(name: &str, step: &str) -> Vec<u8> {
    alfonso_core::wire::request(Op::ConsentAnswer, &sample(name)[step]["params"]).2
}

struct Window {
    rt: Runtime<App>,
    id: String,
    opens: Rc<RefCell<Vec<Call>>>,
    answers: Rc<RefCell<Vec<Arc<AnswerRequest>>>>,
}

/// Lists `cards` on this computer, or on the paired computer `there`, and
/// gives the window's model the asks they make.
fn list(s: &mut App, there: Option<&str>, cards: Vec<Card>) {
    match there {
        Some(computer) => s.data.test_approvals_there(computer, Update::All(cards)),
        None => {
            Shown::apply(&mut s.data.approvals, |held| held.apply(Update::All(cards)));
        }
    }
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
}

/// A live window, active and settled, with sample `name`'s card listed and
/// open in its dialog; nothing has answered the card's open yet.
fn window(name: &str, there: Option<&'static str>) -> Window {
    let mut rt = window_of((1728., 1080.));
    let opens = Rc::new(RefCell::new(Vec::new()));
    let answers = Rc::new(RefCell::new(Vec::new()));
    let (calls, sent) = (opens.clone(), answers.clone());
    rt.window_focus(true);
    rt.update(move |s, _| {
        s.model.source = Source::Live;
        if let Some(computer) = there {
            s.data.scene_paired(computer);
            if name == "cedar/paired" {
                use alfonso_core::wire::computers::{Candidate, Candidates};
                s.data.computers.read = Some(Ok(Candidates {
                    registry: "synced".into(),
                    devices: vec![Candidate {
                        fingerprint: computer.into(),
                        name: "Studio".into(),
                        platform: "macos".into(),
                        state: "paired".into(),
                        online: None,
                        last_seen_ms: None,
                    }],
                    automatic_shares: None,
                }));
            }
        }
        let card = listed(name, s.model.now);
        list(s, there, vec![card]);
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            sent.borrow_mut().push(request.clone());
            None
        }));
        s.panes.ask_dialog.preview_wire = Some(Box::new(move |call| {
            calls.borrow_mut().push(call.clone());
            None
        }));
    });
    settle(&mut rt, 2);
    let id = rt.state.data.approvals.cards.keys().next().unwrap().clone();
    let mut window = Window {
        rt,
        id,
        opens,
        answers,
    };
    window.open_card();
    window
}

impl Window {
    fn open_card(&mut self) {
        let id = self.id.clone();
        self.rt.update(move |s, _| {
            assert!(open(
                s,
                crate::dialog::one_holder::By::Itself(s.windows.first_id()),
                &id
            ));
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        });
        settle(&mut self.rt, 3);
    }

    fn close_card(&mut self) {
        self.rt.update(|s, _| s.close_dialog(s.windows.first_id()));
        settle(&mut self.rt, 3);
    }

    fn opened(&self) -> &Opened {
        match &*self.rt.state.windows.first().dialog {
            Some(Dialog::Ask(opened)) => opened,
            _ => panic!("the card is not open"),
        }
    }

    fn opens(&self) -> usize {
        self.opens.borrow().len()
    }

    fn call(&self, at: usize) -> Call {
        self.opens.borrow()[at].clone()
    }

    /// Lands `result` as the reply to open `at`.
    fn land(&mut self, at: usize, result: Result<Reply, OpenFailed>) {
        let call = self.call(at);
        self.rt
            .update(move |s, _| s.data.preview_replies.push(OpenReply { call, result }));
        settle(&mut self.rt, 4);
    }

    /// Lands the sample's own reply to open `at`.
    fn land_sample(&mut self, name: &str, at: usize) {
        let result = Ok(reply(name, &self.id));
        self.land(at, result);
    }

    fn shows(&self, words: &str) -> bool {
        self.rt
            .elements()
            .into_iter()
            .any(|element| element.text.as_deref() == Some(words) && !element.exiting)
    }

    fn allow_answerable(&self) -> bool {
        rows::answerable(&self.rt.state, self.rt.state.windows.first_id(), 0)
    }

    fn number(&mut self, digit: &str) {
        self.rt.key(KeyEvent {
            key: Key::Text(digit.into()),
            mods: Mods::default(),
        });
        settle(&mut self.rt, 3);
    }

    /// The window stops being active, then becomes it again and settles.
    fn leave_and_return(&mut self) {
        self.rt.window_focus(false);
        settle(&mut self.rt, 3);
        self.rt.window_focus(true);
        self.rt.update(|s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        });
        settle(&mut self.rt, 3);
    }

    fn answered(&self) -> Vec<Arc<AnswerRequest>> {
        self.answers.borrow().clone()
    }
}

#[test]
fn the_served_cedar_header_and_sending_computer_come_from_the_card_and_route() {
    for (name, there) in [("cedar/local", None), ("cedar/paired", Some(THERE))] {
        let mut w = window(name, there);
        assert_eq!(w.opens(), 1);
        assert_eq!(w.call(0).place.computer(), there);
        assert_eq!(w.shows("Cedar asks"), there.is_none());
        assert_eq!(w.shows("Cedar on Studio asks"), there.is_some());
        assert!(w.shows("Send this email with Apple Mail?"));
        assert!(!w.allow_answerable());
        w.land_sample(name, 0);
        assert!(w.shows(&text_of(name)));
        assert!(w.allow_answerable());
        assert!(w.answered().is_empty());
        // The question names the app. Only where the app is on another
        // computer does a line of its own say so.
        assert_eq!(w.shows("Apple Mail on Studio"), there.is_some());
        assert!(!w.shows("Apple Mail"));
    }
}

#[test]
fn a_mail_card_never_suggests_an_unnamed_peer_is_this_computer() {
    let mut w = window("apple/paired", Some(THERE));
    assert!(w.shows("Apple Mail on another computer"));
    assert!(!w.shows("Apple Mail"));
    w.land_sample("apple/paired", 0);
    assert!(w.shows("Apple Mail on another computer"));
    assert!(w.answered().is_empty());
}

#[test]
fn the_served_mail_card_keeps_the_filer_and_the_route_separate_from_the_question() {
    for (name, there) in [("apple/local", None), ("apple/paired", Some(THERE))] {
        let mut w = window(name, there);
        assert_eq!(w.opens(), 1);
        assert_eq!(w.call(0).place.computer(), there);
        assert_eq!(w.shows("ALF asks"), there.is_none());
        assert_eq!(w.shows("ALF on another computer asks"), there.is_some());
        assert!(w.shows("Allow fixture-alfonso to send this email with Apple Mail?"));
        assert!(!w.allow_answerable());
        w.land_sample(name, 0);
        assert!(w.shows(&text_of(name)));
        assert!(w.shows("Send") && w.shows("Don't send"));
        assert!(w.allow_answerable());
        assert!(w.answered().is_empty());
        w.number("1");
        let answers = w.answered();
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0].body(), sent_by(name, "approve"));
    }
}

#[test]
fn one_activation_sends_only_the_complete_email_shown_on_this_device() {
    for (name, there) in [(SEND, None), (REMOTE_SEND, Some(THERE))] {
        let mut w = window(name, there);
        assert_eq!(w.call(0).place.computer(), there);
        w.number("1");
        assert!(w.answered().is_empty());
        w.land_sample(name, 0);
        assert!(w.shows(&text_of(name)));
        assert!(w.shows("Send"));
        assert!(w.allow_answerable());
        if there.is_some() {
            w.number("1");
        } else {
            let rect = rect_of(&w.rt, "option-1").unwrap();
            click(&mut w.rt, rect);
        }
        let answered = w.answered();
        assert_eq!(answered.len(), 1, "{name}: Send should need one press");
        assert_eq!(answered[0].body(), sent_by(name, "approve"));
        w.number("1");
        assert_eq!(w.answered().len(), 1);
    }
}

#[test]
fn screen_reader_answers_with_the_preview_read_before_the_computer_took_focus() {
    use crate::source::screen_reader::played;
    let mut w = window(SEND, None);
    played::begin(&mut w.rt);
    w.land_sample(SEND, 0);
    assert!(w.allow_answerable());
    let revision = w.opened().approval_revision.get();
    played::activate(&mut w.rt, "option-1");
    assert_eq!(played::questions(&w.rt).len(), 1);
    assert!(w.answered().is_empty());
    // This fixture normally pins the gate as settled. Let the window's
    // focus changes start and end the real dwell for this activation.
    w.rt.update(|s, _| s.windows.first_mut().gate.unsettle());
    w.rt.window_focus(false);
    settle(&mut w.rt, 3);
    assert_ne!(w.opened().approval_revision.get(), revision);
    assert!(!w.shows(&text_of(SEND)));
    played::answer(&mut w.rt, true);
    assert!(
        w.answered().is_empty(),
        "the pressed window has not returned yet"
    );
    w.rt.window_focus(true);
    settle(&mut w.rt, 2);
    w.rt.frame(alfonso_core::gate::DWELL.as_secs_f64() + 0.1);
    settle(&mut w.rt, 4);
    let answers = w.answered();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].body(), sent_by(SEND, "approve"));
    assert_eq!(
        w.opens(),
        1,
        "a new open would replace the reviewed challenge"
    );
    assert_eq!(played::questions(&w.rt).len(), 1);
    settle(&mut w.rt, 4);
    assert_eq!(w.answered().len(), 1, "the receipt was used up");
}

#[test]
fn a_read_preview_receipt_is_not_for_another_card_choice_or_text_version() {
    for changed in ["card", "choice", "text"] {
        let mut w = window(SEND, None);
        w.land_sample(SEND, 0);
        let id = w.id.clone();
        w.rt.update(|s, _| {
            let window = s.windows.first_id();
            let card = &s.data.approvals.cards[&id];
            let choice = card
                .options
                .iter()
                .find(|choice| choice.effect == "grant")
                .unwrap();
            let operation =
                alfonso_core::panes::ask_dialog::approval::operation(&card.id, &choice.label);
            let receipt = s
                .read_preview(window, &operation, &choice.id, |card, text| {
                    AnswerRequest::previewed(card, &choice.id, Some(text))
                })
                .expect("a laid-out preview");
            let mut other = operation;
            match changed {
                "card" => other.target = "another card".into(),
                "choice" => other.choice = "another choice".into(),
                _ => {
                    let card = s.data.approvals.cards.get_mut(&id).unwrap();
                    let text = card.transient_preview.as_mut().unwrap().as_mut().unwrap();
                    text.bytes += 1;
                }
            }
            let now = crate::gate::now(s);
            s.windows
                .first_mut()
                .gate
                .confirm_assistive(vec![other.clone()], now);
            assert!(
                s.admit_read_preview(
                    window,
                    "option-1",
                    &other,
                    crate::gate::PreviewPress::Answer,
                    receipt
                )
                .is_none(),
                "{changed}"
            );
        });
        assert!(w.answered().is_empty());
    }
}

#[test]
fn a_send_click_cannot_cross_to_a_replacement_preview() {
    let mut w = window(SEND, None);
    w.land_sample(SEND, 0);
    let [x, y, width, height] = rect_of(&w.rt, "option-1").unwrap();
    let (x, y) = (x + width / 2., y + height / 2.);
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(0.);
    reconnect(&mut w);
    w.land_sample(SEND, 1);
    assert!(w.allow_answerable());
    w.rt.pointer_up(x, y);
    settle(&mut w.rt, 3);
    assert!(w.answered().is_empty());
    w.number("1");
    assert_eq!(w.answered().len(), 1);
    assert_eq!(w.answered()[0].body(), sent_by(SEND, "approve"));
}

#[test]
fn the_local_card_opens_its_text_once_and_allows_only_on_that_text_shown_whole() {
    let mut w = window(LOCAL, None);
    assert_eq!(w.opens(), 1, "one open as the card came in sight");
    assert_eq!(w.call(0).card, w.id);
    assert!(w.shows(texts::OPENING));
    assert!(!w.allow_answerable());
    // A press on Allow, first or second, does nothing while it opens.
    w.number("1");
    w.number("1");
    assert!(rect_of(&w.rt, "option-1-tag").is_none());
    assert!(w.answered().is_empty());
    for _ in 0..5 {
        settle(&mut w.rt, 2);
    }
    assert_eq!(w.opens(), 1, "a frame opened it again");
    w.land_sample(LOCAL, 0);
    assert!(w.shows(&text_of(LOCAL)), "the text is drawn as it is");
    assert!(!w.shows(texts::OPENING));
    assert!(w.allow_answerable(), "the whole text was laid out");
    w.number("1");
    assert!(w.answered().is_empty(), "the first press only readies");
    w.number("1");
    let answered = w.answered();
    assert_eq!(answered.len(), 1);
    assert_eq!(answered[0].body(), sent_by(LOCAL, "approve"));
    assert_eq!(w.opens(), 1, "the answer opened nothing more");
}

#[test]
fn decline_goes_without_waiting_for_the_text() {
    let mut w = window(LOCAL, None);
    assert!(w.shows(texts::OPENING));
    w.number("2");
    w.number("2");
    let answered = w.answered();
    assert_eq!(answered.len(), 1);
    let mut decline = sample(LOCAL)["decline"]["params"].clone();
    decline["elicitationId"] = w.id.clone().into();
    assert_eq!(
        answered[0].body(),
        alfonso_core::wire::request(Op::ConsentAnswer, &decline).2,
        "a decline carries no challenge"
    );
}

#[test]
fn leaving_the_window_drops_the_text_and_coming_back_opens_it_afresh() {
    let mut w = window(LOCAL, None);
    w.land_sample(LOCAL, 0);
    let text = text_of(LOCAL);
    assert!(w.shows(&text));
    w.rt.window_focus(false);
    settle(&mut w.rt, 3);
    assert!(
        !w.shows(&text),
        "the text stayed drawn in an inactive window"
    );
    assert!(!w.allow_answerable());
    assert!(w.opened().preview.bound().is_none(), "the text stayed held");
    // A reply to the first open that comes back late shows nothing.
    w.land_sample(LOCAL, 0);
    assert!(!w.shows(&text));
    assert_eq!(w.opens(), 1, "nothing opens while the window isn't active");
    w.rt.window_focus(true);
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    settle(&mut w.rt, 3);
    assert_eq!(w.opens(), 2, "coming back opens the text afresh");
    assert!(w.shows(texts::OPENING));
    w.land_sample(LOCAL, 0);
    assert!(
        !w.shows(&text),
        "the first open's reply showed on the second"
    );
    w.land_sample(LOCAL, 1);
    assert!(w.shows(&text));
    assert!(w.allow_answerable());
}

/// The connection to the daemon drops while the window stays active: the
/// card opens its text afresh over the new connection.
fn reconnect(w: &mut Window) {
    w.rt.update(|s, _| {
        crate::source::connection::connection_changed(
            &mut s.data,
            subc_client_rs::ConnectionState::Dropped,
        );
    });
    settle(&mut w.rt, 3);
}

#[test]
fn a_held_click_or_a_first_press_never_crosses_to_another_opening() {
    let mut w = window(LOCAL, None);
    w.land_sample(LOCAL, 0);
    // The pointer goes down on Allow while one open shows its text...
    let [x, y, width, height] = rect_of(&w.rt, "option-1").expect("Allow is drawn");
    let (x, y) = (x + width / 2., y + height / 2.);
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(0.);
    // ...and comes up once another open shows the same text, the window
    // active all along.
    reconnect(&mut w);
    w.land_sample(LOCAL, 1);
    assert!(w.allow_answerable());
    w.rt.pointer_up(x, y);
    settle(&mut w.rt, 3);
    assert!(
        w.answered().is_empty(),
        "a held click crossed to a new open"
    );
    assert!(
        rect_of(&w.rt, "option-1-tag").is_none(),
        "a held click readied Allow on a new open"
    );
    // A first key press readies Allow on one open; the second, made on
    // the next, only readies it again.
    w.number("1");
    assert!(rect_of(&w.rt, "option-1-tag").is_some());
    reconnect(&mut w);
    w.land_sample(LOCAL, 2);
    assert!(rect_of(&w.rt, "option-1-tag").is_none());
    w.number("1");
    assert!(
        w.answered().is_empty(),
        "a first press crossed to a new open"
    );
    w.number("1");
    assert_eq!(w.answered().len(), 1);
    assert_eq!(w.answered()[0].body(), sent_by(LOCAL, "approve"));
    // Leaving the window and coming back is a new open as well, but not while
    // the answer that carries this text is under way.
    w.leave_and_return();
    assert_eq!(w.opens(), 3);
}

#[test]
fn a_failed_open_is_tried_again_only_by_try_again() {
    let mut w = window(LOCAL, None);
    w.land(0, Err(OpenFailed::Refused(Refusal::NotPending)));
    assert!(w.shows(texts::FAILED));
    assert!(!w.allow_answerable());
    for _ in 0..5 {
        settle(&mut w.rt, 2);
    }
    w.leave_and_return();
    assert_eq!(w.opens(), 1, "a refused open was sent again by itself");
    assert!(w.shows(texts::FAILED));
    let retry = rect_of(&w.rt, drawn::TRY_AGAIN).expect("Try again is drawn");
    click(&mut w.rt, retry);
    settle(&mut w.rt, 3);
    assert_eq!(w.opens(), 2);
    assert!(w.shows(texts::OPENING));
    w.land_sample(LOCAL, 1);
    assert!(w.shows(&text_of(LOCAL)));
}

#[test]
fn a_card_filed_again_at_the_same_size_says_it_changed_until_opened_afresh() {
    let mut w = window(LOCAL, None);
    w.land_sample(LOCAL, 0);
    let text = text_of(LOCAL);
    let [x, y, width, height] = rect_of(&w.rt, "option-1").unwrap();
    let (x, y) = (x + width / 2., y + height / 2.);
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(0.);
    // Approvals files the card again under the same id, with a marker of
    // the same label and size.
    w.rt.update(|s, _| {
        let mut card = s.data.approvals.cards.values().next().unwrap().clone();
        card.created_at += 1;
        list(s, None, vec![card]);
    });
    settle(&mut w.rt, 3);
    assert!(
        !w.shows(&text),
        "the earlier text stayed on the changed card"
    );
    assert!(w.shows(texts::CHANGED));
    assert!(!w.allow_answerable());
    w.rt.pointer_up(x, y);
    settle(&mut w.rt, 3);
    w.number("1");
    w.number("1");
    assert!(
        w.answered().is_empty(),
        "a press on the changed card answered"
    );
    for _ in 0..5 {
        settle(&mut w.rt, 2);
    }
    assert_eq!(w.opens(), 1, "the changed card opened itself");
    // Opening the card again reads the version listed now.
    w.close_card();
    w.open_card();
    assert_eq!(w.opens(), 2);
    w.land_sample(LOCAL, 1);
    assert!(w.shows(&text));
    w.number("1");
    w.number("1");
    assert_eq!(w.answered().len(), 1);
}

/// Presses Allow twice, as this card asks, and has Approvals refuse it as
/// changed.
fn refuse_as_changed(w: &mut Window) {
    let before = w.answered().len();
    w.number("1");
    w.number("1");
    assert_eq!(w.answered().len(), before + 1);
    let request = w.answered()[before].clone();
    w.rt.update(move |s, _| {
        s.data.approval_replies.push(ApprovalReply {
            request,
            result: AnswerDelivery::NotTaken(consent::PICKS_CHANGED.into()),
        })
    });
    settle(&mut w.rt, 3);
}

#[test]
fn an_allow_refused_as_changed_reads_the_text_afresh_for_another_press() {
    let mut w = window(LOCAL, None);
    w.land_sample(LOCAL, 0);
    refuse_as_changed(&mut w);
    assert_eq!(w.opens(), 2, "the text is read once more");
    assert!(!w.shows(&text_of(LOCAL)) && !w.allow_answerable());
    assert_eq!(w.answered().len(), 1, "nothing goes again by itself");
    w.land_sample(LOCAL, 1);
    assert!(w.shows(&text_of(LOCAL)) && w.allow_answerable());
    w.number("1");
    w.number("1");
    assert_eq!(w.answered().len(), 2);
}

#[test]
fn a_card_that_changed_is_not_read_again_until_it_is_listed_anew() {
    let mut w = window(LOCAL, None);
    w.land_sample(LOCAL, 0);
    refuse_as_changed(&mut w);
    w.land(1, Err(OpenFailed::Refused(Refusal::CardChanged)));
    assert!(w.shows(texts::CHANGED));
    assert!(!w.shows(&text_of(LOCAL)));
    // Coming back, or opening it again, finds the same version listed.
    w.leave_and_return();
    w.close_card();
    w.open_card();
    assert_eq!(w.opens(), 2, "the refused version was read again");
    assert!(w.shows(texts::CHANGED));
    // Once the list shows the card anew, opening it reads it.
    w.rt.update(|s, _| {
        let mut card = s.data.approvals.cards.values().next().unwrap().clone();
        card.created_at += 1;
        list(s, None, vec![card]);
    });
    w.close_card();
    w.open_card();
    assert_eq!(w.opens(), 3);
}

/// Approvals counts only the newest text it gave this computer, so nothing
/// may be read between an answer and what becomes of it.
#[test]
fn the_text_is_not_read_again_while_an_answer_that_carries_it_is_on_its_way() {
    let mut w = window(LOCAL, None);
    w.land_sample(LOCAL, 0);
    w.number("1");
    w.number("1");
    assert_eq!(w.answered().len(), 1);
    w.leave_and_return();
    assert_eq!(w.opens(), 1);
    let request = w.answered()[0].clone();
    w.rt.update(move |s, _| {
        s.data.approval_replies.push(ApprovalReply {
            request,
            result: AnswerDelivery::NotTaken("busy".into()),
        })
    });
    settle(&mut w.rt, 3);
    assert_eq!(
        w.opens(),
        2,
        "the answer is over, so the card opens its text"
    );
}

#[test]
fn a_reply_over_another_connection_or_from_another_computer_is_let_go() {
    let mut w = window(LOCAL, None);
    assert_eq!(w.call(0).place.computer(), None);
    // The connection drops and comes back while the open is on its way.
    reconnect(&mut w);
    assert_eq!(
        w.opens(),
        2,
        "the open was asked again over the new connection"
    );
    w.land_sample(LOCAL, 0);
    assert!(!w.shows(&text_of(LOCAL)));
    w.land_sample(LOCAL, 1);
    assert!(w.shows(&text_of(LOCAL)));
    // The same card id now listed by a paired computer instead: what this
    // computer's open showed goes, and the paired one is asked.
    w.rt.update(|s, _| {
        let card = s.data.approvals.cards.values().next().unwrap().clone();
        list(s, None, Vec::new());
        s.data.scene_paired(THERE);
        list(s, Some(THERE), vec![card]);
    });
    settle(&mut w.rt, 3);
    assert!(!w.shows(&text_of(LOCAL)));
    assert_eq!(w.opens(), 3);
    assert_eq!(
        w.call(2).place.computer(),
        Some(THERE),
        "the open goes to the computer that lists the card now"
    );
    // The reply to this computer's open shows nothing on the paired card.
    w.land_sample(LOCAL, 1);
    assert!(!w.shows(&text_of(LOCAL)));
}

#[test]
fn covering_or_closing_the_card_drops_its_text() {
    let mut w = window(LOCAL, None);
    w.land_sample(LOCAL, 0);
    let text = text_of(LOCAL);
    assert!(w.shows(&text));
    let held = Rc::new(std::cell::Cell::new(true));
    let under = held.clone();
    w.rt.update(move |s, _| {
        s.cover_with_reader(s.windows.first_id(), Dialog::SettingsChange, None);
        under.set(s.windows.first().covered_dialogs.iter().any(
            |(dialog, _)| matches!(dialog, Dialog::Ask(opened) if opened.preview.bound().is_some()),
        ));
    });
    assert!(!held.get(), "the covered card still holds its text");
    w.rt.frame(0.);
    assert!(!w.shows(&text), "the covered card still drew its text");
    // Uncovered, the card opens its text afresh.
    w.rt.update(|s, _| {
        if !matches!(&*s.windows.first().dialog, Some(Dialog::Ask(_))) {
            s.close_dialog(s.windows.first_id());
        }
    });
    settle(&mut w.rt, 3);
    assert_eq!(w.opened().id, w.id);
    assert_eq!(w.opens(), 2);
    w.land_sample(LOCAL, 1);
    assert!(w.shows(&text));
    w.close_card();
    assert!(!w.shows(&text));
    w.land_sample(LOCAL, 1);
    assert!(!w.shows(&text), "a reply after closing showed");
}

#[test]
fn the_paired_computers_card_opens_over_its_link_and_declines_as_recorded() {
    let mut w = window(PAIRED, Some(THERE));
    assert_eq!(w.opens(), 1);
    assert_eq!(w.call(0).place.computer(), Some(THERE));
    w.land_sample(PAIRED, 0);
    assert!(w.shows(&text_of(PAIRED)));
    w.leave_and_return();
    assert!(!w.shows(&text_of(PAIRED)));
    assert_eq!(w.opens(), 2);
    w.number("2");
    w.number("2");
    let answered = w.answered();
    assert_eq!(answered.len(), 1);
    let mut decline = sample(PAIRED)["decline"]["params"].clone();
    decline["elicitationId"] = w.id.clone().into();
    assert_eq!(
        answered[0].body(),
        alfonso_core::wire::request(Op::ConsentAnswer, &decline).2
    );
}

#[test]
fn the_text_is_plain_readable_and_scrolls_apart_from_the_card() {
    let mut w = window("cut-notice.json", None);
    w.land_sample("cut-notice.json", 0);
    let text = text_of("cut-notice.json");
    let element = |rt: &Runtime<App>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .unwrap_or_else(|| panic!("{key} is drawn"))
    };
    let shown = element(&w.rt, drawn::BOX);
    assert_eq!(shown.role, "document");
    assert_eq!(shown.label.as_deref(), Some("Draft"));
    assert!(shown.focusable, "the keyboard can reach the text");
    let key = drawn::text_key(w.opened().serial, w.opened().preview.open_number());
    let words = element(&w.rt, &key);
    assert_eq!(words.text.as_deref(), Some(text.as_str()));
    assert!(
        !w.allow_answerable(),
        "Allow stood ready before the end of the text was in sight"
    );
    // The wheel over the text scrolls it, not the card.
    let [x, y, width, height] = shown.rect;
    let top = words.rect[1];
    w.rt.wheel(x + width / 2., y + height / 2., -200.);
    settle(&mut w.rt, 3);
    assert!(
        element(&w.rt, &key).rect[1] < top,
        "the wheel didn't scroll the text"
    );
    assert_eq!(element(&w.rt, drawn::BOX).rect[1], y, "the card scrolled");
    // So do the keys, once the box has the keyboard.
    let top = element(&w.rt, &key).rect[1];
    w.rt.update(|_, tx| tx.focus(drawn::BOX, true));
    w.rt.key(KeyEvent {
        key: Key::PageDown,
        mods: Mods::default(),
    });
    settle(&mut w.rt, 3);
    assert!(
        element(&w.rt, &key).rect[1] < top,
        "Page Down didn't scroll the text"
    );
    assert_eq!(element(&w.rt, drawn::BOX).rect[1], y);
    w.rt.wheel(x + width / 2., y + height / 2., -1_000_000.);
    settle(&mut w.rt, 3);
    assert!(
        w.allow_answerable(),
        "Allow still waits at the end of the text"
    );
    // What stands in its place is said too, and Try again is a button.
    let mut w = window(LOCAL, None);
    let status = element(&w.rt, drawn::STATUS);
    assert_eq!(status.role, "status");
    assert_eq!(status.label.as_deref(), Some(texts::OPENING));
    w.land(0, Err(OpenFailed::Unreadable));
    let retry = element(&w.rt, drawn::TRY_AGAIN);
    assert_eq!(retry.role, "button");
    assert_eq!(retry.label.as_deref(), Some(texts::TRY_AGAIN));
    assert!(retry.focusable);
}

/// The card of a tool can bring up to 80 KiB: a page of many lines, or a
/// command that is all one line. Its text is drawn whole, scrolls in its own
/// box and leaves the card's buttons where they can be pressed.
#[test]
fn the_longest_texts_scroll_and_leave_the_buttons_in_reach() {
    let page = "A line of the page that goes to Notion.\n".repeat(2_048);
    let command = "select id, name from orders where total > 40; ".repeat(1_780);
    for words in [&page, &command] {
        assert!((80_000..=81_920).contains(&words.len()), "{}", words.len());
    }
    // What Service Connections files, among it a line without a space.
    let filed = |name: &str| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures/approval-card-previews-v1")
            .join(name);
        let filed: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let text = filed["transient_preview"]["text"].as_str().unwrap();
        text.to_owned()
    };
    let recorded = ["many-lines.json", "long-line.json", "cut.json"].map(filed);
    for words in [page, command].into_iter().chain(recorded) {
        let mut long = sample(LOCAL);
        long["get"]["reply"]["result"]["transientPreview"]["bytes"] = words.len().into();
        long["preview_open"]["reply"]["result"]["text"] = words.as_str().into();
        let mut w = window(LOCAL, None);
        w.close_card();
        let card = long["get"]["reply"]["result"].clone();
        w.rt.update(move |s, _| {
            let mut card = consent::card(&card).unwrap();
            card.created_at = s.model.now;
            card.expires_at = Some(s.model.now + 60_000);
            list(s, None, vec![card]);
        });
        settle(&mut w.rt, 2);
        w.open_card();
        let body = serde_json::to_vec(&long["preview_open"]["reply"]).unwrap();
        let open = w.opens() - 1;
        let began = std::time::Instant::now();
        w.land(open, Ok(read(&w.id, &body).unwrap()));
        eprintln!("{} bytes drawn in {:?}", words.len(), began.elapsed());
        assert!(
            !w.allow_answerable(),
            "most of the text wasn't in sight yet"
        );
        let shown = |w: &Window, key: &str| {
            let elements = w.rt.elements().into_iter();
            let mut elements = elements.filter(|element| !element.exiting);
            let element = elements.find(|element| element.key.as_deref() == Some(key));
            element.unwrap_or_else(|| panic!("{key} is drawn"))
        };
        let [x, y, width, height] = shown(&w, drawn::BOX).rect;
        assert!(y >= 0. && y + height < 1080., "the box is in the window");
        let key = drawn::text_key(w.opened().serial, w.opened().preview.open_number());
        let whole = shown(&w, &key);
        assert_eq!(whole.text.as_deref(), Some(words.as_str()));
        assert!(whole.rect[3] > 4. * height, "far more than the box shows");
        w.rt.wheel(x + width / 2., y + height / 2., -1_000_000.);
        settle(&mut w.rt, 3);
        let end = shown(&w, &key).rect;
        assert!(end[1] + end[3] <= y + height + 1., "the end can be read");
        assert!(w.allow_answerable(), "the end was in sight");
        // The box took the wheel. Allow stands below it and still answers.
        assert_eq!(shown(&w, drawn::BOX).rect[1], y);
        let allow = top_of(&w.rt, "Create draft once").expect("Allow is drawn");
        assert!(allow > y + height && allow < 1080. - 20.);
        w.number("1");
        w.number("1");
        assert_eq!(w.answered().len(), 1);
    }
}

#[test]
fn a_plain_card_opens_nothing_and_answers_as_before() {
    let mut w = window(LOCAL, None);
    w.rt.update(|s, _| {
        let mut card = s.data.approvals.cards.values().next().unwrap().clone();
        card.transient_preview = None;
        list(s, None, vec![card]);
    });
    w.close_card();
    w.opens.borrow_mut().clear();
    w.open_card();
    assert_eq!(w.opens(), 0);
    assert!(rect_of(&w.rt, drawn::BOX).is_none());
    assert!(w.allow_answerable());
    w.number("1");
    w.number("1");
    let answered = w.answered();
    assert_eq!(answered.len(), 1);
    let sent: Value = serde_json::from_slice(answered[0].body()).unwrap();
    assert!(
        !String::from_utf8_lossy(answered[0].body()).contains("previewChallenge"),
        "{sent}"
    );
}

#[test]
fn a_window_a_script_drives_opens_nothing() {
    let mut w = window(LOCAL, None);
    w.close_card();
    let id = w.id.clone();
    w.rt.update(move |s, _| {
        s.windows.first_mut().gate.look_only();
        assert!(open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id
        ));
    });
    settle(&mut w.rt, 3);
    assert_eq!(w.opens(), 1, "a look-only window opened the text");
    assert!(top_of(&w.rt, texts::OPENING).is_some());
}

#[test]
fn a_lost_allow_is_not_sent_again_by_itself_and_a_retry_sends_its_bytes() {
    let mut w = window(LOCAL, None);
    w.land_sample(LOCAL, 0);
    w.number("1");
    w.number("1");
    let request = w.answered()[0].clone();
    w.rt.update(move |s, _| {
        s.data.approval_replies.push(ApprovalReply {
            request,
            result: AnswerDelivery::Uncertain("The answer timed out.".into()),
        })
    });
    for _ in 0..5 {
        settle(&mut w.rt, 2);
    }
    assert_eq!(
        w.answered().len(),
        1,
        "a lost Allow was sent again by itself"
    );
    assert_eq!(w.opens(), 1, "a lost Allow opened the text again");
    assert!(w.shows(&text_of(LOCAL)));
    // An answer that wasn't taken goes again only on two fresh presses,
    // as the same request, carrying the challenge of the text still shown.
    let request = w.answered()[0].clone();
    w.rt.update(move |s, _| {
        s.data.approval_replies.push(ApprovalReply {
            request,
            result: AnswerDelivery::NotTaken("The answer was not taken.".into()),
        })
    });
    settle(&mut w.rt, 3);
    assert_eq!(w.answered().len(), 1);
    w.number("1");
    w.number("1");
    let answered = w.answered();
    assert_eq!(answered.len(), 2);
    assert!(
        Arc::ptr_eq(&answered[0], &answered[1]),
        "the request was rebuilt"
    );
}

#[test]
fn an_allow_that_needs_this_computers_check_still_waits_for_it() {
    let mut w = window(LOCAL, None);
    w.rt.update(|s, _| {
        let mut card = s.data.approvals.cards.values().next().unwrap().clone();
        card.require_presence = Some(true);
        list(s, None, vec![card]);
    });
    settle(&mut w.rt, 3);
    w.land_sample(LOCAL, 0);
    assert!(w.shows(&text_of(LOCAL)));
    w.number("1");
    w.number("1");
    let answered = w.answered();
    assert_eq!(answered.len(), 1);
    assert_eq!(answered[0].body(), sent_by(LOCAL, "approve"));
    assert_eq!(
        answered[0].timeout(),
        std::time::Duration::from_secs(300),
        "the Allow didn't wait for this computer's check"
    );
}
