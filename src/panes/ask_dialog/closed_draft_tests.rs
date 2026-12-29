//! A question that closes while the person writes to it: the box stays under
//! their hands, and what it holds goes to the Fonso's own chat on one press
//! made for that. No message leaves: the chat's outbox hands each to a list.

use alfonso_core::gate::Gate;
use alfonso_core::input::KeyChoice;
use alfonso_core::model::Secret;
use alfonso_core::panes::ask_dialog::closed_draft as rules;
use alfonso_core::wire::outbox::Sent;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};

use super::answer_tests::{Shared as Wire, live, press, sent};
use super::closed_draft::{COPY, DISCARD, DISCARD_CONFIRM, OPEN_CHAT, SENT};
use super::*;
use crate::screen_tests::{click, physical_return, rect_of, settle, top_of};
use crate::state::FIRST;
use crate::{ApprovalScene, AskScene, approval_sample};

const WORDS: &str = "Which path do you mean?";

/// The sample question open in a live window, its Fonso's chat ready to
/// take a message, with every message handed over kept in a list.
fn asking() -> (Runtime<App>, Wire, String) {
    let (mut rt, wire) = live(AskScene::Plain, vec![]);
    let id = id(&rt);
    let agent = asked(&rt).agent;
    rt.update(move |s, _| {
        s.chat_sends = Some(Vec::new());
        let row = serde_json::from_value(serde_json::json!({
            "agentId": agent, "activity": "idle",
            "residence": { "harness": "broca", "session": "ses_own_chat", "state": "active" }
        }))
        .unwrap();
        s.data.residences.rows.insert(agent, row);
    });
    settle(&mut rt, 2);
    (rt, wire, id)
}

fn id(rt: &Runtime<App>) -> String {
    super::answer_tests::opened(rt).expect("the ask's dialog")
}

fn dialog(rt: &Runtime<App>) -> &Opened {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened,
        _ => panic!("no ask is open"),
    }
}

fn asked(rt: &Runtime<App>) -> Ask {
    dialog(rt).held.borrow().clone()
}

/// The Fonso closes question `id`.
fn closes(rt: &mut Runtime<App>, id: &str) {
    let id = id.to_owned();
    rt.update(move |s, _| {
        s.model.asks.retain(|ask| ask.id != id);
        super::answer_tests::list_asks(s);
    });
    settle(rt, 3);
}

/// The time a new control must have stood before a press counts passes.
fn waits(rt: &mut Runtime<App>) {
    // Each frame takes the gate's clock from the window's own.
    rt.frame(1.);
    settle(rt, 2);
}

/// Puts `words` into the open question's box of `field`, and into the
/// drafts file as typing them does.
fn write(rt: &mut Runtime<App>, field: &'static str, words: &str) {
    let (id, words) = (id(rt), words.to_owned());
    rt.update(move |s, _| super::replace_field(s, &id, field, &words));
    settle(rt, 2);
}

fn stage(rt: &mut Runtime<App>, id: &str, field: &'static str) {
    let id = id.to_owned();
    rt.update(move |s, _| scenes::stage_photos(s, &id, field));
    settle(rt, 3);
}

fn pictures(rt: &Runtime<App>, id: &str, field: &str) -> usize {
    rt.state
        .panes
        .ask_dialog
        .kept
        .get(&draft_at(id, field))
        .map_or(0, |kept| kept.staged.len())
}

fn messages(rt: &Runtime<App>) -> &[Sent] {
    rt.state.chat_sends.as_deref().unwrap()
}

/// The text the element keyed `key` shows.
fn shown(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
}

fn focused_in(rt: &Runtime<App>, key: &str) -> bool {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is not drawn"));
    rt.elements().into_iter().any(|e| {
        e.focused
            && !e.exiting
            && (x..=x + w).contains(&e.rect[0])
            && (y..=y + h).contains(&e.rect[1])
    })
}

fn send_key(field: &str) -> String {
    format!("{field}-send")
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is not drawn"));
    click(rt, rect);
    settle(rt, 3);
}

/// A click in the text of field `key`, away from what stands over it.
fn into(rt: &mut Runtime<App>, key: &str) {
    tap(rt, key);
    assert!(focused_in(rt, key), "the click didn't reach {key}");
}

#[test]
fn the_box_keeps_its_place_focus_words_and_pictures_when_the_question_closes() {
    for (field, key, two, long) in [
        (ASKED, QUESTION, true, false),
        (ANSWER, OWN_WORDS, true, false),
        (ASKED, QUESTION, false, false),
        // The new line takes a second row here.
        (ASKED, QUESTION, false, true),
        (ASKED, QUESTION, true, true),
    ] {
        let (mut rt, _, id) = asking();
        if !two {
            rt.update(|s, _| {
                scenes::lay_out(s, rules_layout());
            });
        }
        if long {
            let agent = asked(&rt).agent;
            rt.update(move |s, _| {
                let row = s.model.agents.iter_mut().find(|row| row.id == agent);
                row.unwrap().name = "ObservatoryAccessibilityAndWayfindingCoordinator".into();
            });
        }
        stage(&mut rt, &id, field);
        into(&mut rt, key);
        press(&mut rt, Key::Text(WORDS.into()));
        let kind = MentionField::from_draft_key(field).unwrap();
        let before = rect_of(&rt, &composer_key(kind)).unwrap();
        closes(&mut rt, &id);
        assert_eq!(
            rect_of(&rt, &composer_key(kind)),
            Some(before),
            "the {field} box moved (two columns: {two}, long name: {long})"
        );
        // What stands under it doesn't run into it.
        let under = |key: &str| rect_of(&rt, key).unwrap();
        let line = under(if field == ASKED {
            QUESTION_LINE
        } else {
            "ask-answer-note"
        });
        let copy = under(&if field == ASKED {
            COPY.to_owned()
        } else {
            format!("{COPY}-answer")
        });
        assert!(line[1] >= before[1] + before[3] && line[1] + line[3] <= copy[1] + 1.);
        assert!(focused_in(&rt, key), "the {field} box lost the keyboard");
        press(&mut rt, Key::Text("!".into()));
        assert_eq!(
            rt.state.panes.ask_dialog.written(&id, field),
            format!("{WORDS}!"),
            "a key after closing"
        );
        assert_eq!(pictures(&rt, &id, field), 2);
        let holds = rules::Holds {
            words: true,
            pictures: 2,
        };
        let name = closed_draft::name(&rt.state, dialog(&rt));
        assert!(
            top_of(&rt, &rules::note(holds, &name)).is_some(),
            "the line"
        );
        assert!(rect_of(&rt, "dismiss").is_none());
    }
}

fn rules_layout() -> AskLayout {
    AskLayout::default().with_width(620.)
}

#[test]
fn an_empty_box_goes_away_and_a_picture_alone_keeps_it() {
    let (mut rt, _, id) = asking();
    into(&mut rt, QUESTION);
    closes(&mut rt, &id);
    assert!(rect_of(&rt, QUESTION).is_none());
    assert!(rect_of(&rt, OWN_WORDS).is_none());
    assert!(rect_of(&rt, COPY).is_none());

    let (mut rt, _, id) = asking();
    stage(&mut rt, &id, ASKED);
    closes(&mut rt, &id);
    assert!(rect_of(&rt, QUESTION).is_some());
    let line = shown(&rt, QUESTION_LINE).unwrap();
    assert!(
        line.starts_with("This question was closed. Your pictures are still here."),
        "{line}"
    );
    assert!(rect_of(&rt, COPY).is_none(), "there are no words to copy");
}

#[test]
fn delivery_proof_refused_files_have_a_saved_owner_before_the_chat_opens() {
    use alfonso_core::wire::outbox::SendState;
    let (mut rt, wire, _) = asking();
    // The sample window has visited the first chat. Introduce another
    // Fonso by its question, without ever opening that Fonso’s chat.
    let mut ask = asked(&rt);
    ask.id = "another-question".into();
    let id = ask.id.clone();
    let agent = "another-fonso";
    rt.update(move |s, _| {
        s.close_dialog(s.windows.first_id());
        let mut row = s.model.agent(&ask.agent).unwrap().clone();
        row.id = agent.into();
        row.name = "Linden".into();
        s.model.agents.push(row);
        ask.agent = agent.into();
        let question = ask.id.clone();
        s.model.asks.push(ask);
        super::answer_tests::list_asks(s);
        s.data.residences.rows.insert(
            agent.into(),
            serde_json::from_value(serde_json::json!({
                "agentId":agent,"activity":"idle",
                "residence":{"harness":"broca","session":"ses_another_chat","state":"active"}
            }))
            .unwrap(),
        );
        super::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &question,
        );
    });
    settle(&mut rt, 3);
    assert_eq!(asked(&rt).agent, agent);
    write(&mut rt, ASKED, WORDS);
    stage(&mut rt, &id, ASKED);
    closes(&mut rt, &id);
    waits(&mut rt);
    assert!(
        !rt.state.has_chat_composer(agent),
        "this chat has already been opened"
    );
    tap(&mut rt, &send_key(QUESTION));
    settle(&mut rt, 3);
    assert_eq!(messages(&rt).len(), 1);
    let first = &messages(&rt)[0];
    assert_eq!(first.agent, agent);
    assert_eq!(first.files.len(), 2);
    assert_eq!(rt.state.drafts.sent()[agent][0].files().len(), 2);
    let receipt = first.id.clone();
    let refusal = serde_json::from_slice(include_bytes!(
        "../../../fixtures/phone-attachments-v3/refusal-files_too_large.json"
    ))
    .unwrap();
    let reply = first.recorded_delivery(Err(subc_client_rs::CallError::Module(refusal)));
    assert!(matches!(reply.state, SendState::TooManyFiles(_)));
    rt.update(move |s, _| {
        s.data.outbox.apply_delivery(&receipt, reply);
    });
    settle(&mut rt, 4);
    assert!(sent(&wire).is_empty());
    assert_eq!(messages(&rt).len(), 1);
    assert!(rt.state.drafts.ask_writing(&id).is_none());
    let saved = rt
        .state
        .drafts
        .sent()
        .get(agent)
        .and_then(|v| v.first())
        .map(|m| m.files().len());
    assert_eq!(saved, Some(2), "no saved owner for the two refused files");
    assert!(!rt.state.has_chat_composer(agent));
    rt.update(|s, _| {
        s.close_dialog(s.windows.first_id());
        s.show_alone(agent.to_owned());
    });
    settle(&mut rt, 4);
    let restored = rt
        .state
        .drafts
        .get(agent)
        .is_some_and(|d| d.text.contains(WORDS));
    assert!(
        restored,
        "editor did not save the refusal, outbox files: {saved:?}, in memory: {}",
        rt.state.data.outbox.sent.len()
    );
    assert_eq!(rt.state.composer(agent).unwrap().files.staged.len(), 2);
    assert!(!rt.state.drafts.sent().contains_key(agent));
    assert_eq!(messages(&rt).len(), 1);
    assert!(rt.state.data.outbox.for_agent(agent).next().is_none());
}

#[test]
fn send_goes_once_to_the_fonsos_chat_and_never_to_the_question() {
    for by_key in [false, true] {
        let (mut rt, wire, id) = asking();
        write(&mut rt, ASKED, WORDS);
        stage(&mut rt, &id, ASKED);
        into(&mut rt, QUESTION);
        let question = asked(&rt);
        closes(&mut rt, &id);
        waits(&mut rt);
        assert!(rt.state.drafts.ask_writing(&id).is_some());
        assert!(messages(&rt).is_empty(), "nothing goes without a press");
        if by_key {
            physical_return(&mut rt);
        } else {
            tap(&mut rt, &send_key(QUESTION));
        }
        settle(&mut rt, 3);
        let went = messages(&rt);
        assert_eq!(went.len(), 1, "by key: {by_key}");
        assert_eq!(went[0].agent, question.agent);
        assert_eq!(went[0].session, "ses_own_chat");
        assert_eq!(went[0].files.len(), 2);
        assert_eq!(
            went[0].text,
            format!(
                "{}\n\n{WORDS}",
                alfonso_core::panes::room::quote_box::quoted(&question.q)
            )
        );
        assert!(sent(&wire).is_empty(), "it went to the closed question");
        assert_eq!(rt.state.drafts.ask_writing(&id), None);
        assert_eq!(pictures(&rt, &id, ASKED), 0);
        assert!(rect_of(&rt, QUESTION).is_none());
        assert!(rect_of(&rt, SENT).is_some());
        assert!(rect_of(&rt, OPEN_CHAT).is_some());
        physical_return(&mut rt);
        settle(&mut rt, 2);
        assert_eq!(messages(&rt).len(), 1, "it went twice");
        tap(&mut rt, OPEN_CHAT);
        assert!(rt.state.windows.first().dialog.is_none());
        assert_eq!(*rt.state.windows.first().focus, question.agent);
    }
}

/// A message that gets nowhere leaves everything as it was, and the line
/// says why.
#[test]
fn a_send_refused_before_the_outbox_keeps_everything_and_says_why() {
    let (mut rt, _, id) = asking();
    write(&mut rt, ASKED, WORDS);
    stage(&mut rt, &id, ASKED);
    closes(&mut rt, &id);
    waits(&mut rt);
    // No connection takes it.
    rt.update(|s, _| s.chat_sends = None);
    settle(&mut rt, 2);
    tap(&mut rt, &send_key(QUESTION));
    let line = shown(&rt, QUESTION_LINE).unwrap();
    assert!(line.contains("nothing is sent"), "{line}");
    assert!(rt.state.data.outbox.sent.is_empty());
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), WORDS);
    assert_eq!(rt.state.drafts.ask_writing(&id).as_deref(), Some(WORDS));
    assert_eq!(pictures(&rt, &id, ASKED), 2);
    assert!(rect_of(&rt, QUESTION).is_some());
}

#[test]
fn a_fonso_with_no_chat_turns_the_button_off_and_says_why() {
    let (mut rt, _, id) = asking();
    write(&mut rt, ASKED, WORDS);
    closes(&mut rt, &id);
    let agent = asked(&rt).agent;
    rt.update(move |s, _| {
        s.data.residences.rows.remove(&agent);
    });
    waits(&mut rt);
    let line = shown(&rt, QUESTION_LINE).unwrap();
    assert!(
        line.contains(crate::state::chat_writes::NO_SESSION),
        "{line}"
    );
    tap(&mut rt, &send_key(QUESTION));
    into(&mut rt, QUESTION);
    physical_return(&mut rt);
    settle(&mut rt, 2);
    assert!(messages(&rt).is_empty());
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), WORDS);
}

/// From the moment the question closed the button sends something else, so
/// neither a press begun before that nor one just after it counts.
#[test]
fn a_press_meant_for_the_question_never_goes_to_the_chat() {
    let (mut rt, wire, id) = asking();
    write(&mut rt, ASKED, WORDS);
    let [x, y, w, h] = rect_of(&rt, &send_key(QUESTION)).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    closes(&mut rt, &id);
    waits(&mut rt);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(messages(&rt).is_empty(), "the pointer's old press sent");
    assert!(sent(&wire).is_empty());

    // The first half second after closing.
    let (mut rt, wire, id) = asking();
    write(&mut rt, ASKED, WORDS);
    into(&mut rt, QUESTION);
    closes(&mut rt, &id);
    tap(&mut rt, &send_key(QUESTION));
    into(&mut rt, QUESTION);
    physical_return(&mut rt);
    rt.frame(0.2);
    physical_return(&mut rt);
    settle(&mut rt, 2);
    assert!(messages(&rt).is_empty(), "a press just after closing sent");
    assert!(sent(&wire).is_empty());
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), WORDS);
    // A press made for the chat then counts.
    waits(&mut rt);
    physical_return(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(messages(&rt).len(), 1);
}

fn return_key(rt: &mut Runtime<App>, pressed: bool, repeat: bool) {
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::Enter,
            mods: Mods::default(),
            text: None,
            consumed_mods: Mods::default(),
            pressed,
            repeat,
        },
        KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        },
        None,
    );
    rt.frame(0.);
}

/// Return goes down while the question waits, which asks the Fonso once.
/// The question closes before it is let go: neither the held key's repeats
/// nor its release send what the box holds by then.
#[test]
fn a_return_held_while_the_question_closes_sends_nothing_to_the_chat() {
    let (mut rt, wire, id) = asking();
    write(&mut rt, ASKED, WORDS);
    into(&mut rt, QUESTION);
    return_key(&mut rt, true, false);
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 1, "the key's own press asked the Fonso");
    rt.update(|s, _| {
        let id = match &*s.windows.first().dialog {
            Some(Dialog::Ask(opened)) => opened.id.clone(),
            _ => panic!("no ask is open"),
        };
        // The Fonso's list took the question, so the box is free again.
        s.panes.ask_dialog.sent_questions.clear();
        if let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog {
            opened.exchange.sending = false;
        }
        super::replace_field(s, &id, ASKED, "And one more thing");
    });
    settle(&mut rt, 2);
    closes(&mut rt, &id);
    waits(&mut rt);
    return_key(&mut rt, true, true);
    return_key(&mut rt, true, true);
    return_key(&mut rt, false, false);
    settle(&mut rt, 2);
    assert!(messages(&rt).is_empty(), "the held key sent");
    assert_eq!(sent(&wire).len(), 1);
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, ASKED),
        "And one more thing"
    );
}

#[test]
fn multiline_closed_question_sends_both_lines_to_chat_and_shows_the_keys() {
    let (mut rt, _, id) = asking();
    rt.update(|s, _| s.input.plain = KeyChoice::NewLine);
    write(&mut rt, ASKED, WORDS);
    into(&mut rt, QUESTION);
    press(&mut rt, Key::End);
    closes(&mut rt, &id);
    waits(&mut rt);
    physical_return(&mut rt);
    settle(&mut rt, 2);
    assert!(messages(&rt).is_empty());
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, ASKED),
        format!("{WORDS}\n")
    );
    assert!(top_of(&rt, "New line").is_some());
    press(&mut rt, Key::Text("The one by the gate?".into()));
    crate::screen_tests::physical_return_with(
        &mut rt,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    settle(&mut rt, 2);
    let went = messages(&rt);
    assert_eq!(went.len(), 1);
    assert_eq!(
        went[0].text,
        format!("> Deploy the release now?\n\n{WORDS}\nThe one by the gate?")
    );
}

#[test]
fn a_window_that_only_looks_sends_and_discards_nothing() {
    let (mut rt, _, id) = asking();
    write(&mut rt, ASKED, WORDS);
    closes(&mut rt, &id);
    waits(&mut rt);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    settle(&mut rt, 2);
    tap(&mut rt, &send_key(QUESTION));
    tap(&mut rt, DISCARD);
    assert!(rect_of(&rt, DISCARD_CONFIRM).is_none());
    assert!(messages(&rt).is_empty());
    assert_eq!(rt.state.drafts.ask_writing(&id).as_deref(), Some(WORDS));
}

/// A question of the person's that wasn't recorded yet goes back into the
/// box with its pictures, before what they are writing by then.
#[test]
fn a_question_on_its_way_comes_back_into_the_box_as_the_ask_closes() {
    let (mut rt, _, id) = asking();
    write(&mut rt, ASKED, WORDS);
    stage(&mut rt, &id, ASKED);
    rt.update(|s, _| {
        let id = match &*s.windows.first().dialog {
            Some(Dialog::Ask(opened)) => opened.id.clone(),
            _ => panic!("no ask is open"),
        };
        super::unsent_scenes::came_back_with(s, &id, s.model.now, &super::unsent_scenes::lost());
    });
    settle(&mut rt, 2);
    assert_eq!(pictures(&rt, &id, ASKED), 0);
    into(&mut rt, QUESTION);
    press(&mut rt, Key::Text("And who pr".into()));
    closes(&mut rt, &id);
    assert_eq!(pictures(&rt, &id, ASKED), 2);
    assert!(focused_in(&rt, QUESTION));
    press(&mut rt, Key::Text("ints it?".into()));
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, ASKED),
        format!("{WORDS}\n\nAnd who prints it?")
    );
}

/// Opens question `ask` from the list of closed ones.
fn reopen(rt: &mut Runtime<App>, ask: &Ask) {
    let ask = ask.clone();
    rt.update(move |s, _| {
        s.close_dialog(FIRST);
        let row = ClosedAsk {
            id: ask.id.clone(),
            question: ask.q.clone(),
            outcome: "dismissed".into(),
            answer: None,
            closed_at: s.model.now,
            ..ClosedAsk::default()
        };
        open_closed(s, By::Itself(s.windows.first_id()), &ask.agent, &row).unwrap();
    });
    settle(rt, 3);
}

#[test]
fn opened_again_it_holds_the_same_and_discard_asks_before_it_drops_both() {
    let (mut rt, _, id) = asking();
    let ask = asked(&rt);
    write(&mut rt, ASKED, WORDS);
    stage(&mut rt, &id, ASKED);
    closes(&mut rt, &id);
    assert!(rt.state.panes.ask_dialog.marks.contains(&id), "no mark");
    reopen(&mut rt, &ask);
    assert!(rect_of(&rt, QUESTION).is_some());
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), WORDS);
    assert_eq!(pictures(&rt, &id, ASKED), 2);
    assert!(rect_of(&rt, "ask-question-photo-tray").is_some());
    assert!(rect_of(&rt, COPY).is_some());

    tap(&mut rt, DISCARD);
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, ASKED),
        WORDS,
        "Discard asks first"
    );
    tap(&mut rt, DISCARD_CONFIRM);
    assert!(rect_of(&rt, QUESTION).is_none());
    assert_eq!(rt.state.drafts.ask_writing(&id), None);
    assert_eq!(pictures(&rt, &id, ASKED), 0);
    assert!(!rt.state.panes.ask_dialog.marks.contains(&id));
    reopen(&mut rt, &ask);
    assert!(rect_of(&rt, QUESTION).is_none());
}

#[test]
fn the_closed_list_marks_a_question_that_keeps_a_draft() {
    let mut rt = crate::screen_tests::window_of((520., 900.));
    rt.update(|s, _| {
        let (_, scene) = closed_draft_scenes::SCENES
            .iter()
            .find(|(name, _)| *name == "ask-closed-draft-list")
            .unwrap();
        scene(s);
    });
    settle(&mut rt, 4);
    let marks: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.text.as_deref() == Some(rules::MARK))
        .collect();
    assert_eq!(marks.len(), 1);
    let row = rect_of(&rt, "closed-ask_kept").unwrap();
    assert!((row[1]..row[1] + row[3]).contains(&marks[0].rect[1]));
}

#[test]
fn a_closed_forms_answers_go_with_their_pictures_and_leave_the_box_beside_them() {
    let (mut rt, wire) = live(AskScene::Form, vec![]);
    let id = id(&rt);
    let (agent, question) = (asked(&rt).agent, asked(&rt).q);
    let ask = id.clone();
    rt.update(move |s, _| {
        s.chat_sends = Some(Vec::new());
        let row = serde_json::from_value(serde_json::json!({
            "agentId": agent, "activity": "idle",
            "residence": { "harness": "broca", "session": "ses_own_chat", "state": "active" }
        }))
        .unwrap();
        s.data.residences.rows.insert(agent, row);
        super::replace_field(s, &ask, "form/retry_window", "45");
    });
    stage(&mut rt, &id, ANSWER);
    write(&mut rt, ASKED, WORDS);
    closes(&mut rt, &id);
    waits(&mut rt);
    assert!(rect_of(&rt, "ask-closed-draft").is_some());
    assert!(rect_of(&rt, QUESTION).is_some());
    tap(&mut rt, recovered::SEND);
    let went = messages(&rt);
    assert_eq!(went.len(), 1);
    assert_eq!(went[0].files.len(), 2);
    assert!(
        went[0]
            .text
            .starts_with(&alfonso_core::panes::room::quote_box::quoted(&question))
    );
    assert!(went[0].text.contains("45"));
    assert!(!went[0].text.contains(WORDS), "it took the question along");
    assert!(sent(&wire).is_empty());
    assert!(rect_of(&rt, "ask-closed-draft").is_none());
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), WORDS);
    assert_eq!(rt.state.drafts.ask_writing(&id).as_deref(), Some(WORDS));
}

/// Cards that carry a secret forget it as they close, and nothing of theirs
/// can reach a chat.
#[test]
fn a_card_with_a_secret_leaves_nothing_behind_and_offers_no_chat() {
    let mut rt = crate::screen_tests::window_of((1728., 1080.));
    rt.update(|s, _| {
        approval_sample(s, ApprovalScene::Typed);
        s.model.source = alfonso_core::model::Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.chat_sends = Some(Vec::new());
        let id = s.data.approvals.cards.keys().next().unwrap().clone();
        assert!(open(s, By::Itself(s.windows.first_id()), &id));
    });
    settle(&mut rt, 3);
    let card = id(&rt);
    assert!(!rules::keeps(&asked(&rt)));
    rt.update(|s, _| {
        let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog else {
            panic!("the card is not open")
        };
        opened.secret.as_mut().unwrap().insert("frundlebip");
    });
    let gone = card.clone();
    rt.update(move |s, _| {
        s.data.approvals.cards.remove(&gone);
        s.model.asks.retain(|ask| ask.id != gone);
    });
    settle(&mut rt, 4);
    if let Some(Dialog::Ask(opened)) = &*rt.state.windows.first().dialog {
        assert!(opened.secret.is_none(), "the field kept its secret");
        assert!(!closed_draft::holds_still(opened));
    }
    assert_eq!(rt.state.drafts.ask_writing(&card), None);
    assert!(!rt.state.panes.ask_dialog.marks.contains(&card));
    for key in [QUESTION, OWN_WORDS, COPY, recovered::SEND] {
        assert!(rect_of(&rt, key).is_none(), "{key}");
    }

    // The same words in a question that turns out to ask for a secret.
    let (mut rt, _, id) = asking();
    write(&mut rt, ASKED, WORDS);
    rt.update(|s, _| {
        if let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog {
            opened.taken.secret = Some(Secret::Unsupported);
        }
    });
    closes(&mut rt, &id);
    assert!(rect_of(&rt, QUESTION).is_none());
    assert!(messages(&rt).is_empty());
}
