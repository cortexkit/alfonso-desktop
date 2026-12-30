use std::time::{Duration, Instant};

use alfonso_core::{
    model::{AskKind, Work},
    panes::words,
};
use rune::{Key, Runtime};
use serde_json::json;

use super::{click, keyboard_at, press_key, press_text, rect_of, window_of};
use crate::{
    chat::{
        levels::Level,
        scenes::cards::{self, Card},
    },
    dialog::{Dialog, work::lookup},
    state::App,
};

fn wait_for(rt: &mut Runtime<App>, expected: &str, condition: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !condition(rt) {
        assert!(Instant::now() < deadline, "did not see {expected}");
        rt.frame(0.);
    }
}

fn setup(cards: &[Card], size: (f32, f32), held: bool) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, tx| {
        let _ = cards::setup(s, cards, Level::Everything);
        s.work_row_reads = Some(Default::default());
        if held {
            let agent = s.windows.get(tx.window_key()).focus.to_string();
            let work = |id: &str, kind: &str, run: Option<&str>, execution: &str| -> Work {
                serde_json::from_value(json!({
                    "id":id, "type":kind, "title":"Field notes", "state":"finished", "run":run,
                    "session":{"runner":"broca","harness":"broca","session":execution},
                    "executions":[{"session":execution,"raw_session":execution,"runner":"broca","harness":"broca","run_ids":[]}],
                })).unwrap()
            };
            s.model.work.insert(agent.clone(), vec![
                work("wi_field_notes", "Mason", None, "session-bg_field_notes"),
                work("sk_reference", "Sidekick", None, "notes-session"),
                work("wi_review", "Consult", Some("run_review"), "review-session"),
                work("wi_survey", "Campaign", Some("run_survey"), "survey-session"),
            ]);
            let mut approval = s.model.asks.first().expect("sample ask").clone();
            approval.id = "acc_sample_ridge".into();
            approval.agent = agent;
            approval.kind = AskKind::Approval;
            approval.expires = None;
            s.model.asks.push(approval);
        }
        tx.focus(crate::holder::pane_key(2), false);
    });
    let key = cards.last().unwrap().key();
    wait_for(&mut rt, &key, |rt| rect_of(rt, &key).is_some());
    rt
}

fn press(rt: &mut Runtime<App>, card: Card) {
    let key = card.key();
    let element = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key.as_str()) && !e.exiting)
        .unwrap_or_else(|| panic!("{} card did not mount", card.name()));
    assert_eq!(element.role, "button", "{} role", card.name());
    assert!(
        !element.focusable,
        "{} changed pane-level Tab order",
        card.name()
    );
    click(rt, element.rect);
}

fn words_page(rt: &Runtime<App>) -> std::sync::Arc<words::Page> {
    let Some(alfonso_core::history::Shown::Words { page, .. }) = rt
        .state
        .windows
        .first()
        .dialog
        .as_ref()
        .and_then(Dialog::reading)
    else {
        panic!("expected Words to open")
    };
    page
}

fn assert_reader(rt: &Runtime<App>, card: Card) {
    let ok = match (&*rt.state.windows.first().dialog, card) {
        (Some(Dialog::Work(_)), Card::Question | Card::Work | Card::Sidekick) => true,
        (Some(Dialog::RunChart(_)), Card::Consult | Card::Campaign) => true,
        (Some(Dialog::Ask(opened)), Card::Approval) => {
            opened.id == "acc_sample_ridge" && opened.is_approval()
        }
        (Some(Dialog::Ask(opened)), Card::Ask) => opened.id == "ask_sample_ridge",
        (Some(Dialog::Conversation(_)), Card::Peer) => true,
        (Some(Dialog::Room(_)), Card::Room) => true,
        (
            Some(Dialog::Words(_)),
            Card::Flow
            | Card::Notice
            | Card::Module
            | Card::Command
            | Card::Running
            | Card::Watch
            | Card::Unknown
            | Card::Batch,
        ) => true,
        _ => false,
    };
    assert!(ok, "{} did not open its reader", card.name());
}

#[test]
fn chat_mail_shows_one_plain_arrival_even_when_opened() {
    const WORDS: &str = "1 new mail to \u{2066}billing@example.com\u{2069}";
    let mut rt = setup(
        &[Card::Room, Card::Mail, Card::Notice],
        (1280., 880.),
        false,
    );
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some(WORDS))
            .count(),
        1
    );
    press(&mut rt, Card::Mail);
    let page = words_page(&rt);
    assert_eq!(page.mark, crate::chat::items::Mark::Mail);
    assert_eq!(page.title, "New mail");
    assert!(matches!(&page.body, words::Body::Text(words) if words.text.as_ref() == WORDS));
    assert!(page.woke.is_none());
}

#[test]
fn compact_arrival_hides_its_heading_and_shows_both_times_only_on_hover() {
    for size in [(980., 640.), (1728., 1080.)] {
        let mut rt = setup(&[Card::Question], size, false);
        let key = Card::Question.key();
        let now = rt.state.model.now;
        let clock = |at| alfonso_core::model::written_at(at, now, rt.state.zone());
        let (asked, woke) = (clock(now - 60_000), clock(now));
        assert_ne!(asked, woke);
        let expected = format!("Asked {asked} · Woken {woke}");
        assert!(!rt.elements().iter().any(|e| {
            !e.exiting
                && e.text
                    .as_deref()
                    .is_some_and(|t| t == asked || t.starts_with("Woken") || t.contains("1 item"))
        }));
        let before = rect_of(&rt, &key).unwrap();
        let [x, y, w, h] = before;
        assert!(rt.help_tooltip().is_none());
        rt.pointer_move(x + w * 0.6, y + h / 2.);
        super::settle(&mut rt, 60);
        assert_eq!(
            rt.help_tooltip().map(|(text, _)| text),
            Some(expected.as_str())
        );
        assert_eq!(rect_of(&rt, &key), Some(before));
        rt.pointer_move(1., 1.);
        super::settle(&mut rt, 60);
        assert!(rt.help_tooltip().is_none());
    }
}

#[test]
fn compact_arrival_keyboard_focus_shows_the_time_once_and_preserves_group_count() {
    let mut rt = setup(&[Card::Batch, Card::Peer], (1280., 880.), false);
    let now = rt.state.model.now;
    let time = alfonso_core::model::written_at(now, now, rt.state.zone());
    let expected = format!("Woken {time}");
    assert!(super::top_of(&rt, "Woken · 3 items").is_some());
    assert!(
        !rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(time.as_str()))
    );
    press_key(&mut rt, Key::Up);
    super::settle(&mut rt, 4);
    let agent = rt.state.windows.first().focus.clone();
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, 2, &agent)
            .and_then(|chat| chat.ringed()),
        Some(Card::Peer.key().as_str())
    );
    assert_eq!(
        rt.help_tooltip().map(|(text, _)| text),
        Some(expected.as_str())
    );
    press_key(&mut rt, Key::Enter);
    super::settle(&mut rt, 4);
    assert_reader(&rt, Card::Peer);
    assert!(rt.help_tooltip().is_none());
}

#[test]
fn compact_arrival_switching_to_pointer_releases_the_keyboards_hint() {
    let mut rt = setup(&[Card::Question, Card::Peer], (1280., 880.), false);
    let now = rt.state.model.now;
    let time = alfonso_core::model::written_at(now, now, rt.state.zone());
    let earlier = alfonso_core::model::written_at(now - 60_000, now, rt.state.zone());
    press_key(&mut rt, Key::Up);
    super::settle(&mut rt, 4);
    assert_eq!(rt.help_tooltip().unwrap().0, format!("Woken {time}"));
    let [x, y, w, h] = rect_of(&rt, &Card::Question.key()).unwrap();
    rt.pointer_move(x + w / 2., y + h / 2.);
    super::settle(&mut rt, 60);
    assert_eq!(
        rt.help_tooltip().unwrap().0,
        format!("Asked {earlier} · Woken {time}")
    );
    rt.pointer_move(1., 1.);
    super::settle(&mut rt, 60);
    assert!(rt.help_tooltip().is_none());
    press_key(&mut rt, Key::Up);
    super::settle(&mut rt, 4);
    assert_eq!(
        rt.help_tooltip().unwrap().0,
        format!("Asked {earlier} · Woken {time}")
    );
}

#[test]
fn compact_arrival_outgoing_card_keeps_urgency_and_status_at_both_lengths() {
    use crate::chat::{
        items::{Item, Note, Tone},
        pane::Chat,
    };
    for level in [Level::Work, Level::Everything] {
        let mut rt = window_of((1280., 880.));
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        let mut card = sent_card("NORTH");
        card.time = "21:11".into();
        card.urgent = true;
        card.status = Some(Note::new("Queued".to_owned(), Tone::Warning));
        rt.update(move |s, tx| {
            s.show_alone(agent.clone());
            s.put_chat(
                &agent,
                Chat::new(vec![Item::Message(card)], false, String::new(), level),
            );
            s.pane_focus(None, 2, true);
            tx.focus(crate::holder::pane_key(2), false);
        });
        super::settle(&mut rt, 8);
        let [x, y, w, h] = rect_of(&rt, "message-sent-card").expect("sent message card");
        assert!(super::top_of(&rt, "Urgent").is_some());
        assert!(super::top_of(&rt, "Queued").is_some());
        assert!(super::top_of(&rt, "21:11").is_none());
        rt.pointer_move(x + w / 2., y + h / 2.);
        super::settle(&mut rt, 60);
        assert_eq!(rt.help_tooltip().unwrap().0, "Sent 21:11");
    }
}

#[test]
fn pressing_each_arrival_opens_its_own_reader_without_asking_the_gate() {
    for &card in cards::CARDS {
        if card == Card::ClosedApproval {
            continue;
        }
        let mut rt = setup(&[card], (900., 700.), true);
        let _ = crate::gate::take_attempted();
        press(&mut rt, card);
        assert_reader(&rt, card);
        assert!(
            crate::gate::take_attempted().is_empty(),
            "{} card asked the gate for an operation",
            card.name()
        );
    }
}

#[test]
fn a_room_card_opens_the_room_at_its_post_with_the_cards_wake_line() {
    let mut rt = setup(&[Card::Room], (900., 700.), false);
    let _ = crate::gate::take_attempted();
    press(&mut rt, Card::Room);
    let Some(alfonso_core::history::Shown::Room(open)) = rt
        .state
        .windows
        .first()
        .dialog
        .as_ref()
        .and_then(Dialog::reading)
    else {
        panic!("a room card must open the room")
    };
    // The room and the post are the ones the wake record names, and the
    // card's own text stands by for a room that can't be read.
    assert_eq!((open.room.as_str(), open.at), ("rm_field", Some(42)));
    assert!(
        open.fallback
            .as_deref()
            .is_some_and(|text| text.contains("The log is ready")),
        "the card's text stands by: {:?}",
        open.fallback
    );
    // Opening it changes nothing in the Rooms place and sends nothing.
    assert!(crate::gate::take_attempted().is_empty());
}

#[test]
fn enter_on_each_arrival_opens_the_same_reader_as_pressing_the_card() {
    use rune::Key;
    for &card in cards::CARDS {
        let mut rt = setup(&[card], (900., 700.), true);
        let agent = rt.state.windows.first().focus.clone();
        let expected = card.key();
        let _ = crate::gate::take_attempted();
        // A batch has a card after the representative used by the pointer test.
        for _ in 0..5 {
            if rt
                .state
                .chat_reader(crate::state::FIRST, 2, &agent)
                .and_then(|chat| chat.ringed())
                == Some(&expected)
            {
                break;
            }
            press_key(&mut rt, Key::Up);
        }
        assert_eq!(
            rt.state
                .chat_reader(crate::state::FIRST, 2, &agent)
                .and_then(|chat| chat.ringed()),
            Some(expected.as_str()),
            "ring on {}",
            card.name()
        );
        press_key(&mut rt, Key::Enter);
        if card == Card::ClosedApproval {
            assert!(
                matches!(&*rt.state.windows.first().dialog, Some(Dialog::Words(_))),
                "closed approval opens its words"
            );
        } else {
            assert_reader(&rt, card);
        }
        assert!(crate::gate::take_attempted().is_empty());
    }
}

#[test]
fn a_message_card_opens_the_two_alfonsos_conversation_at_its_message() {
    let mut rt = setup(&[Card::Peer], (900., 700.), false);
    press(&mut rt, Card::Peer);
    let Some(alfonso_core::history::Shown::Conversation(opening)) = rt
        .state
        .windows
        .first()
        .dialog
        .as_ref()
        .and_then(Dialog::reading)
    else {
        panic!("a message card must open the conversation")
    };
    // The pair is the two agents the wake record names, whoever's chat the
    // card is in, and the dialog opens at the card's own message.
    let mut pair = [opening.other.as_str(), opening.own.as_str()];
    pair.sort_unstable();
    assert_eq!(pair, ["agent_north", "agent_orbit"]);
    assert_eq!(opening.at.as_deref(), Some("pm_marker"));
    assert!(
        opening
            .fallback
            .as_deref()
            .is_some_and(|text| text.contains("western marker")),
        "the card's text stands by for a refused read"
    );
}

/// A message card as the chat builds it for a `peer_send` call of its own
/// Alfonso: the recipient by name, and no id.
fn sent_card(to: &str) -> crate::chat::items::Arrival {
    use crate::chat::items::{Arrival, ArrivalReading, Party};
    use alfonso_core::panes::opens::Opens;
    let words = "The western marker is set.";
    Arrival {
        id: "sent-card".into(),
        reading: std::sync::Arc::new(ArrivalReading {
            opens: Opens::Sent {
                to: Some(to.into()),
                message: None,
            },
            body: Some(words::Body::Text(words::Words::whole(words))),
            ..ArrivalReading::default()
        }),
        from: Party::Alfonso {
            name: "NORTH".into(),
            id: None,
        },
        to: Some(Party::Alfonso {
            name: to.into(),
            id: None,
        }),
        subject: None,
        lead: None,
        text: words.into(),
        time: String::new(),
        urgent: false,
        ended: None,
        status: None,
    }
}

#[test]
fn a_sent_peer_reply_follows_the_confirmed_id_not_a_namesake() {
    use crate::chat::items::Party;
    let mut rt = window_of((980., 640.));
    let own = rt.state.windows.first().focus.to_string();
    let mut peers = rt.state.model.agents.iter().filter(|a| a.id != own);
    let old_name = peers.next().unwrap().name.clone();
    let id = peers.next().unwrap().id.clone();
    let mut card = sent_card(&old_name);
    card.to = Some(Party::Alfonso {
        name: old_name,
        id: Some(id.clone()),
    });
    rt.update(move |s, tx| {
        crate::chat::arrival::open(s, Some(&own), &card, Default::default(), tx)
    });
    let Some(alfonso_core::history::Shown::Conversation(opening)) = rt
        .state
        .windows
        .first()
        .dialog
        .as_ref()
        .and_then(Dialog::reading)
    else {
        panic!("a known recipient opens the conversation")
    };
    assert_eq!(
        opening.other, id,
        "a different Fonso now uses the recipient’s old name"
    );
}

#[test]
fn a_sent_peer_reply_to_an_absent_id_does_not_open_a_namesake() {
    use crate::chat::items::Party;
    let mut rt = window_of((980., 640.));
    let own = rt.state.windows.first().focus.to_string();
    let old_name = rt
        .state
        .model
        .agents
        .iter()
        .find(|a| a.id != own)
        .unwrap()
        .name
        .clone();
    let mut card = sent_card(&old_name);
    card.to = Some(Party::Alfonso {
        name: old_name,
        id: Some("agent_absent".into()),
    });
    rt.update(move |s, tx| {
        crate::chat::arrival::open(s, Some(&own), &card, Default::default(), tx)
    });
    assert!(
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Words(_))),
        "no known recipient: show only this message"
    );
}

#[test]
fn a_sent_message_card_opens_the_same_conversation_as_a_received_one() {
    let mut rt = window_of((900., 700.));
    let own = rt.state.windows.first().focus.to_string();
    let other = rt
        .state
        .model
        .agents
        .iter()
        .find(|agent| agent.id != own)
        .expect("the sample fleet has a second Fonso")
        .clone();
    let card = sent_card(&other.name);
    let agent = own.clone();
    rt.update(move |s, tx| {
        crate::chat::arrival::open(s, Some(&agent), &card, Default::default(), tx)
    });
    let Some(alfonso_core::history::Shown::Conversation(opening)) = rt
        .state
        .windows
        .first()
        .dialog
        .as_ref()
        .and_then(Dialog::reading)
    else {
        panic!("a sent message card must open the conversation")
    };
    // The chat's Alfonso stands on the dialog's own side, as for a message
    // it received, and the model's list of Alfonsos gives the recipient's id
    // for its name.
    assert_eq!(
        (opening.own.as_str(), opening.other.as_str()),
        (own.as_str(), other.id.as_str())
    );
    assert!(opening.sent);
    assert_eq!(
        opening.fallback.as_deref(),
        Some("The western marker is set.")
    );

    // A recipient that is not on that list has no conversation this window
    // can read, so the card opens its own words, as before.
    let card = sent_card("NOBODY-HERE");
    let agent = own.clone();
    rt.update(move |s, tx| {
        crate::chat::arrival::open(s, Some(&agent), &card, Default::default(), tx)
    });
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Words(_))
    ));
}

#[test]
fn delivered_work_card_retains_its_work_item_id_and_opens_the_worker() {
    let mut rt = setup(&[Card::Work], (900., 700.), true);
    press(&mut rt, Card::Work);
    assert!(
        rt.state.work_row_reads.as_ref().unwrap().calls.is_empty(),
        "a card for loaded work must not send work.row"
    );
    assert!(
        matches!(*rt.state.windows.first().dialog, Some(Dialog::Work(_))),
        "the delivered work card did not keep its work item id"
    );
}

#[test]
fn an_unlisted_work_card_shows_not_found_only_after_the_reply() {
    let mut rt = setup(&[Card::MissingWork], (900., 700.), false);
    press(&mut rt, Card::MissingWork);
    wait_for(&mut rt, lookup::FINDING, |rt| {
        super::top_of(rt, lookup::FINDING).is_some()
    });
    assert_eq!(
        rt.state.work_row_reads.as_ref().unwrap().calls[0].1,
        json!({"method":"work.row", "params":{"id":"wi_unlisted"}})
    );
    let sample: serde_json::Value =
        serde_json::from_str(include_str!("../../fixtures/work-row-v1/not-found.json")).unwrap();
    let refusal = serde_json::from_value(sample["reply"].clone()).unwrap();
    send_work(
        &mut rt,
        alfonso_core::wire::work_row::reply(Err(subc_client_rs::CallError::Module(refusal))),
    );
    wait_for(&mut rt, lookup::NOT_FOUND, |rt| {
        super::top_of(rt, lookup::NOT_FOUND).is_some()
    });
    assert_eq!(words_page(&rt).reason.as_deref(), Some(lookup::NOT_FOUND));
    assert!(super::top_of(&rt, lookup::FINDING).is_none());
}

fn send_work(rt: &mut Runtime<App>, answer: alfonso_core::wire::work_row::Outcome) {
    rt.update(move |s, _| {
        s.work_row_reads
            .as_mut()
            .unwrap()
            .replies
            .pop_front()
            .unwrap()
            .send(answer)
            .unwrap()
    });
}

fn field_notes_reply() -> alfonso_core::wire::work_row::Outcome {
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../fixtures/work-row-v1/worker-by-execution.json"
    ))
    .unwrap();
    let mut reply = sample["reply"].clone();
    // Give the window fixture's card its own work and a supported transcript.
    reply["result"]["id"] = json!("wi_field_notes");
    reply["result"]["title"] = json!("Field notes");
    reply["result"]["session"] = json!({
        "runner":"broca", "harness":"broca", "session":"alfonso:field-notes-session"
    });
    reply["result"]["executions"][0] = json!({
        "executionId":"bg_field_notes", "rawSession":"field-notes-session",
        "runner":"broca", "harness":"broca", "session":"alfonso:field-notes-session", "runIds":[]
    });
    alfonso_core::wire::work_row::reply(Ok(serde_json::to_vec(&reply).unwrap()))
}

// Reuse the renderer so the second picture keeps the glyphs already uploaded
// by the first frame.
fn work_pictures() -> Option<impl FnMut(&mut Runtime<App>, &str)> {
    use rune::render::write_png;

    let folder = std::path::PathBuf::from(std::env::var_os("ALFONSO_WORK_ROW_PICTURES")?);
    let (width, height) = (1400, 1000);
    let mut pictures = super::gpu::Pictures::sized(width, height);
    Some(move |rt: &mut Runtime<App>, name: &str| {
        rt.frame(0.);
        write_png(&folder.join(name), width, height, &pictures.capture(rt)).unwrap();
    })
}

#[test]
fn a_worker_question_looks_up_its_execution_once_and_opens_the_answer() {
    let mut rt = setup(&[Card::Question], (1400., 1000.), false);
    let agent = rt.state.windows.first().focus.clone();
    press(&mut rt, Card::Question);
    wait_for(&mut rt, lookup::FINDING, |rt| {
        super::top_of(rt, lookup::FINDING).is_some()
    });
    assert_eq!(
        rt.state.work_row_reads.as_ref().unwrap().calls,
        [(
            agent.clone(),
            json!({"method":"work.row", "params":{"id":"bg_field_notes"}})
        )]
    );
    press_key(&mut rt, Key::Escape);
    press(&mut rt, Card::Question);
    wait_for(&mut rt, lookup::FINDING, |rt| {
        super::top_of(rt, lookup::FINDING).is_some()
    });
    assert_eq!(rt.state.work_row_reads.as_ref().unwrap().calls.len(), 1);
    let mut pictures = work_pictures();
    if let Some(capture) = &mut pictures {
        capture(&mut rt, "finding.png");
    }
    send_work(&mut rt, field_notes_reply());
    wait_for(&mut rt, "the fetched work dialog", |rt| {
        crate::dialog::work::opened(&rt.state, crate::state::FIRST).is_some()
    });
    let (subject, key) = crate::dialog::work::opened(&rt.state, crate::state::FIRST)
        .unwrap()
        .reader()
        .unwrap();
    assert!(
        matches!(subject, crate::chat::subject::Subject::Work { agent: owner, .. } if owner == agent)
    );
    assert_eq!(key, ("broca".into(), "alfonso:field-notes-session".into()));
    if let Some(capture) = &mut pictures {
        rt.update(|s, _| {
            let page = crate::chat::scenes::reply(include_bytes!(
                "../../fixtures/phone-reader-live-ids-v3/09-page-run-ended.json"
            ));
            s.data.hold_chat_page(&key, &page);
        });
        capture(&mut rt, "opened.png");
    }
}

#[test]
fn a_work_reply_cannot_open_over_a_dialog_the_person_opened_while_waiting() {
    let mut rt = setup(&[Card::Question, Card::Flow], (1100., 850.), false);
    press(&mut rt, Card::Question);
    wait_for(&mut rt, lookup::FINDING, |rt| {
        super::top_of(rt, lookup::FINDING).is_some()
    });
    press_key(&mut rt, Key::Escape);
    press(&mut rt, Card::Flow);
    assert_eq!(words_page(&rt).title, "Automation · evening-checks");

    send_work(&mut rt, field_notes_reply());
    wait_for(&mut rt, "the work reply cached", |rt| {
        rt.state
            .windows
            .first()
            .work_search
            .has_found("bg_field_notes")
    });
    assert!(
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Words(_))),
        "the work reply must not replace the dialog opened while it was out"
    );
    assert_eq!(words_page(&rt).title, "Automation · evening-checks");

    press_key(&mut rt, Key::Escape);
    press(&mut rt, Card::Question);
    assert!(
        crate::dialog::work::opened(&rt.state, crate::state::FIRST).is_some(),
        "a new press opens the cached row"
    );
    assert_eq!(rt.state.work_row_reads.as_ref().unwrap().calls.len(), 1);
}

#[test]
fn an_approval_card_that_no_longer_waits_opens_its_words() {
    let mut rt = setup(&[Card::ClosedApproval], (900., 700.), true);
    let _ = crate::gate::take_attempted();
    press(&mut rt, Card::ClosedApproval);
    assert_eq!(
        words_page(&rt).reason.as_deref(),
        Some(words::approval_closed(sentences::Language::English).as_str())
    );
    assert!(crate::gate::take_attempted().is_empty());
}

#[test]
fn an_assistive_press_matches_a_pointer_press_and_escape_restores_the_chat_pane() {
    // A flow's digest: a card that opens Words. A message card opens the
    // conversation dialog, which has its own tests.
    let mut rt = setup(&[Card::Flow], (900., 700.), false);
    let pane = crate::holder::pane_key(2);
    let key = Card::Flow.key();
    wait_for(&mut rt, "the chat pane focused", |rt| {
        keyboard_at(rt).as_deref() == Some(pane.as_str())
    });
    assert!(rt.accessibility_action(&key, rune::accesskit::Action::Click, None));
    wait_for(&mut rt, "the card’s Words", |rt| {
        matches!(*rt.state.windows.first().dialog, Some(Dialog::Words(_)))
    });
    let from_assistive = words_page(&rt);
    assert_eq!(from_assistive.title, "Automation · evening-checks");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    press_text(&mut rt, "c");
    assert_eq!(
        clipboard.content().unwrap().text(),
        "One instrument needs a second reading.\n\nThe measurement is due before dusk.\n\nCheck it again or mark it for tomorrow."
    );
    press_key(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(keyboard_at(&rt).as_deref(), Some(pane.as_str()));
    press(&mut rt, Card::Flow);
    assert_eq!(words_page(&rt), from_assistive);
    press_key(&mut rt, Key::Escape);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(pane.as_str()));
}

#[test]
fn words_dialog_paints_dragged_text_with_the_window_selection_colour() {
    let mut rt = setup(&[Card::Command], (900., 700.), false);
    press(&mut rt, Card::Command);
    let command = "check-markers --ridge west";
    let target = |rt: &Runtime<App>| {
        rt.elements().into_iter().find(|el| {
            !el.exiting
                && el.path.contains("/words-command/")
                && el.text.as_deref() == Some(command)
        })
    };
    wait_for(&mut rt, "the command in the Words dialog", |rt| {
        target(rt).is_some()
    });
    let node = target(&rt).unwrap();
    let [x, y, w, h] = node.rect;
    let [text_w, _] = node.text_size.expect("measured command text");
    let highlight = |rt: &Runtime<App>| {
        rt.instances
            .iter()
            .find(|draw| {
                let [left, top, wide, high] = draw.rect;
                draw.params[1] == rune::render::KIND_RECT
                    && (left - x).abs() <= 1.
                    && wide > text_w / 2.
                    && wide <= w + 1.
                    && top >= y - 1.
                    && top + high <= y + h + 1.
            })
            .map(|draw| draw.fill)
    };
    assert_eq!(highlight(&rt), None, "no highlight before the drag");

    let line = y + h / 2.;
    let end = x + w.min(text_w) - 0.5;
    rt.pointer_move(x + 0.5, line);
    rt.pointer_down(x + 0.5, line);
    rt.frame(0.);
    rt.pointer_move(end, line);
    rt.frame(0.);
    rt.pointer_up(end, line);
    rt.frame(0.);
    rt.update(|_, tx| {
        assert_eq!(tx.text_selection().unwrap().text(), command);
    });

    let colour = rt.state.palette.text_selection;
    let expected = if rt.srgb_blend() {
        colour.premul_srgb(1.)
    } else {
        colour.premul(1.)
    };
    assert_eq!(
        highlight(&rt),
        Some(expected),
        "the Words dialog must paint the app's selection colour"
    );
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Reads {
    work: Option<alfonso_core::wire::transcript::Key>,
    closed_ask: Option<String>,
    chart: Option<String>,
}

fn reads(s: &App) -> Reads {
    Reads {
        work: crate::dialog::work::opened(s, crate::state::FIRST)
            .and_then(|work| work.reader())
            .map(|(_, key)| key),
        closed_ask: crate::panes::ask_dialog::read_due(s, crate::state::FIRST).map(|(id, _)| id),
        chart: s
            .data
            .run_charts
            .first()
            .and_then(|read| read.runs.picked.clone()),
    }
}

#[test]
fn twenty_frames_after_a_press_ask_for_no_read_beyond_the_opened_readers_own() {
    for card in [
        Card::Flow,
        Card::Work,
        Card::Question,
        Card::Sidekick,
        Card::Consult,
        Card::Campaign,
        Card::Ask,
        Card::Approval,
    ] {
        let mut rt = setup(&[card], (900., 700.), true);
        let direct = match card {
            Card::Flow => Reads::default(),
            _ => {
                rt.update(|s, tx| {
                    let agent = s.windows.get(tx.window_key()).focus.to_string();
                    match card {
                        Card::Ask => {
                            crate::panes::ask_dialog::open_from_chat(
                                s,
                                crate::dialog::one_holder::By::Press(tx),
                                &agent,
                                &crate::chat::items::Opens {
                                    ask: "ask_sample_ridge".into(),
                                    outcome: "".into(),
                                    answer: None,
                                    closed_at: 0,
                                },
                                "Which chart?",
                            );
                        }
                        Card::Approval => {
                            assert!(crate::panes::ask_dialog::open(
                                s,
                                crate::dialog::one_holder::By::Press(tx),
                                "acc_sample_ridge"
                            ));
                        }
                        _ => {
                            let id = match card {
                                Card::Sidekick => "sk_reference",
                                Card::Consult => "wi_review",
                                Card::Campaign => "wi_survey",
                                _ => "wi_field_notes",
                            };
                            let item = s.model.work[&agent]
                                .iter()
                                .find(|item| item.id == id)
                                .unwrap()
                                .clone();
                            assert!(crate::dialog::work::open_item(s, &agent, &item, tx));
                        }
                    }
                });
                let direct = reads(&rt.state);
                rt.update(|s, tx| {
                    s.close_dialog(tx.window_key());
                    tx.focus(crate::holder::pane_key(2), false);
                });
                wait_for(&mut rt, "the chat back in view", |rt| {
                    rt.state.windows.first().dialog.is_none() && rect_of(rt, &card.key()).is_some()
                });
                direct
            }
        };
        press(&mut rt, card);
        assert_reader(&rt, card);
        for frame in 0..=20 {
            assert_eq!(
                reads(&rt.state),
                direct,
                "{} card on frame {frame}",
                card.name()
            );
            rt.frame(0.);
        }
    }
}

#[test]
fn command_words_show_command_ending_output_and_only_a_recorded_cut() {
    for (card, ending, output, cut) in [
        (Card::Command, "Exit 1 · took 3 m 00 s", "Mark 30:", true),
        (
            Card::Running,
            "Still running, 20 m 00 s so far",
            "Checking the ridge.",
            false,
        ),
        (
            Card::Watch,
            "Watch matched · Still running, 20 m 00 s so far",
            "Checking the ridge.",
            false,
        ),
    ] {
        let mut rt = setup(&[card], (900., 700.), false);
        press(&mut rt, card);
        let has = |needle| {
            rt.elements()
                .iter()
                .any(|e| e.text.as_ref().is_some_and(|words| words.contains(needle)))
        };
        assert!(
            has("check-markers --ridge west"),
            "{} command missing",
            card.name()
        );
        assert!(has(ending), "{} ending missing", card.name());
        assert!(has(output), "{} output missing", card.name());
        assert_eq!(has("The record holds only the end of the output."), cut);
    }
}

#[test]
fn history_steps_out_of_and_back_into_words() {
    let mut rt = setup(&[Card::Flow], (900., 700.), false);
    press(&mut rt, Card::Flow);
    let page = words_page(&rt);
    assert!(rt.state.can_go(crate::state::FIRST, false));
    rt.update(|s, tx| s.go(false, tx));
    wait_for(&mut rt, "Words closed", |rt| {
        rt.state.windows.first().dialog.is_none()
    });
    rt.update(|s, tx| s.go(true, tx));
    wait_for(&mut rt, "Words reopened", |rt| {
        matches!(*rt.state.windows.first().dialog, Some(Dialog::Words(_)))
    });
    assert_eq!(words_page(&rt), page);
}

#[test]
fn a_refused_work_read_opens_the_cards_own_words_instead() {
    let mut rt = setup(&[Card::Work], (900., 700.), true);
    press(&mut rt, Card::Work);
    let (_, key) = crate::dialog::work::opened(&rt.state, crate::state::FIRST)
        .unwrap()
        .reader()
        .unwrap();
    // The dialog has begun to show the chat, and the refusal answers that.
    super::settle(&mut rt, 2);
    rt.update(|s, _| {
        let refused = alfonso_chat::list::follow::Failure::Refused {
            code: "chat_not_readable".into(),
            message: "The read was refused".into(),
            detail: None,
        };
        s.data.refuse_chat_list(&key, refused);
    });
    wait_for(
        &mut rt,
        "the work card's Words after its read was refused",
        |rt| matches!(*rt.state.windows.first().dialog, Some(Dialog::Words(_))),
    );
    let page = words_page(&rt);
    assert!(page.reason.is_some());
    assert!(
        matches!(&page.body, words::Body::Text(words) if words.text.contains("field notes are ready"))
    );
}

#[test]
fn a_batch_opens_at_the_item_in_the_whole_delivery() {
    let mut rt = setup(&[Card::Batch], (900., 700.), false);
    press(&mut rt, Card::Batch);
    let page = words_page(&rt);
    let words::Body::Text(words) = &page.body else {
        panic!("a batch holds text")
    };
    assert!(words.text.contains("The first survey is ready."));
    assert!(words.text.contains("Finish the chart."));
    assert!(
        super::top_of(
            &rt,
            "This arrived together with 2 other things; all of it is shown."
        )
        .is_some()
    );
    wait_for(&mut rt, "the excerpt's opening words in sight", |rt| {
        let Some(scroll) = rect_of(rt, "words-scroll") else {
            return false;
        };
        rect_of(rt, "words-item-start")
            .is_some_and(|start| start[1] >= scroll[1] && start[1] < scroll[1] + scroll[3])
    });
}

#[test]
fn a_long_notice_scrolls_inside_its_header_and_footer_at_narrow_width() {
    let mut rt = setup(&[Card::Long], (900., 700.), false);
    press(&mut rt, Card::Long);
    let [_, y, width, height] = rect_of(&rt, crate::dialog::SURFACE).unwrap();
    assert!((width - 720.).abs() < 1.);
    assert!(y >= 16. && y + height <= 684.);
    let header = rect_of(&rt, crate::dialog::HEAD).unwrap();
    let footer = rect_of(&rt, crate::dialog::FOOT).unwrap();
    let [x, y, w, h] = rect_of(&rt, "words-scroll").unwrap();
    rt.wheel(x + w / 2., y + h / 2., -800.);
    rt.frame(0.);
    assert_eq!(rect_of(&rt, crate::dialog::HEAD), Some(header));
    assert_eq!(rect_of(&rt, crate::dialog::FOOT), Some(footer));
}

#[test]
fn a_script_can_open_words_but_cannot_copy_or_save_settings() {
    let config = super::dialog_widths::Config::new();
    let mut rt = config.window(true);
    rt.update(|s, tx| {
        let _ = cards::setup(s, &[Card::Flow], Level::Everything);
        tx.focus(crate::holder::pane_key(2), false);
    });
    let key = Card::Flow.key();
    wait_for(&mut rt, &key, |rt| rect_of(rt, &key).is_some());
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("unchanged");
    rt.use_clipboard(&clipboard);
    let _ = crate::gate::take_attempted();
    press(&mut rt, Card::Flow);
    assert_eq!(words_page(&rt).mark, words::Mark::Flow);
    assert_eq!(rect_of(&rt, crate::dialog::SURFACE).unwrap()[2], 480.);
    press_text(&mut rt, "c");
    assert_eq!(clipboard.content().unwrap().text(), "unchanged");
    assert!(crate::gate::take_attempted().is_empty());
    press_key(&mut rt, Key::Escape);
    assert!(std::fs::read_dir(&config.0).unwrap().next().is_none());
}
