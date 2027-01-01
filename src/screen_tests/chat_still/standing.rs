use super::*;
use crate::chat::items::{Action, Does, Item, Sending, SendingKind, User};
use crate::chat::pane::Chat;
use crate::shown::ShownBy;

fn own_row(rt: &Runtime<App>) -> rune::ElementInfo {
    let elements = rt.elements();
    let inside = format!("{}/", list_of(rt).expect("the chat is drawn").path);
    let words = elements
        .iter()
        .find(|e| {
            !e.exiting
                && e.path.starts_with(&inside)
                && e.text.as_deref() == Some("The words sent in c-own.")
        })
        .expect("the person's message is drawn");
    let name = words.path[inside.len()..].split('/').next().unwrap();
    let path = format!("{inside}{name}");
    elements
        .into_iter()
        .find(|e| !e.exiting && e.path == path)
        .expect("the message's row")
}

fn controls(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .filter(|key| key.starts_with("sent-") && key.ends_with("-c-own"))
        .collect()
}

fn person(id: &str, waiting: bool) -> Item {
    Item::User(User {
        id: id.into(),
        text: format!("The words sent in {id}."),
        quote: None,
        about: None,
        time: String::new(),
        photos: 0,
        files: Vec::new(),
        changed_by: Vec::new(),
        sending: waiting.then(|| Sending {
            kind: SendingKind::Floating,
            text: "Queued: sends when the current turn ends".into(),
            reason: None,
            actions: vec![Action {
                label: "Delete".into(),
                does: Some(Does::Delete),
            }],
            press: None,
            tip: None,
        }),
    })
}

fn people(waiting: bool, above: bool, below: bool) -> Vec<Item> {
    let mut rows: Vec<_> = (0..24)
        .map(|i| person(&format!("earlier-{i}"), false))
        .collect();
    if above {
        rows.push(person("arrived-above", false));
    }
    rows.push(person("c-own", waiting));
    if below {
        rows.push(person("next", false));
    }
    rows
}

fn waiting_chat() -> (Runtime<App>, String) {
    let mut rt = window_of((1280., 460.));
    let agent = rt.state.model.agents[0].id.clone();
    rt.update(|s, _| {
        // Move the presented rows through delivery without writing to a session.
        s.draws_samples = true;
        s.show_pane_alone(agent.clone(), alfonso_core::views::Component::Chat);
        s.put_chat(
            &agent,
            Chat::new(
                people(true, false, false),
                true,
                String::new(),
                Level::Everything,
            ),
        );
    });
    settle(&mut rt, 8);
    (rt, agent)
}

fn show(rt: &mut Runtime<App>, agent: &str, live: bool, above: bool, below: bool) {
    rt.update(|s, _| {
        ShownBy::apply_key(&mut s.chats, agent, |chats| {
            chats
                .get_mut(agent)
                .unwrap()
                .replace(people(false, above, below), live, String::new());
            true
        })
    });
}

#[test]
fn the_sending_line_stays_empty_until_a_row_arrives_below() {
    let (mut rt, agent) = waiting_chat();

    let before = own_row(&rt).rect[3];
    assert!(controls(&rt).iter().any(|key| key == "sent-state-c-own"));
    assert!(controls(&rt).iter().any(|key| key == "sent-delete-c-own"));

    show(&mut rt, &agent, true, false, false);
    for _ in 0..4 {
        tick(&mut rt);
        assert_eq!(
            own_row(&rt).rect[3],
            before,
            "taking the message alone must not shrink its row"
        );
        assert!(controls(&rt).is_empty());
    }

    show(&mut rt, &agent, true, false, true);
    tick(&mut rt);
    assert!(
        own_row(&rt).rect[3] < before,
        "the new row and the empty line change together"
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some("The words sent in next."))
    );
}

#[test]
fn ending_without_a_reply_leaves_room_until_the_list_changes_again() {
    let (mut rt, agent) = waiting_chat();
    let before = own_row(&rt).rect[3];
    show(&mut rt, &agent, true, false, false);
    settle(&mut rt, 8);
    show(&mut rt, &agent, false, false, false);
    settle(&mut rt, 8);
    assert_eq!(own_row(&rt).rect[3], before);

    show(&mut rt, &agent, false, true, false);
    tick(&mut rt);
    assert!(own_row(&rt).rect[3] < before);
}

#[test]
fn a_reader_away_from_the_end_keeps_the_empty_room_until_it_is_out_of_sight() {
    let (mut rt, agent) = waiting_chat();
    let list = list_of(&rt).unwrap();
    let viewport = list.viewport.clone();
    rt.update(|_, tx| tx.scroll_by(viewport, 0., -12.));
    settle(&mut rt, 6);
    assert_eq!(rt.scroll_at_bottom(&list.viewport), Some(false));
    let before = own_row(&rt);
    assert!(
        before.rect[1] < list.rect[1] + list.rect[3],
        "the status is still in sight"
    );

    show(&mut rt, &agent, true, false, false);
    tick(&mut rt);
    show(&mut rt, &agent, true, false, true);
    settle(&mut rt, 8);
    assert_eq!(own_row(&rt).rect[3], before.rect[3]);

    let viewport = list.viewport.clone();
    rt.update(|_, tx| tx.scroll_by(viewport, 0., -260.));
    settle(&mut rt, 6);
    rt.update(|_, tx| tx.scroll_by(list.viewport, 0., 1_000.));
    settle(&mut rt, 6);
    assert!(own_row(&rt).rect[3] < before.rect[3]);
}
