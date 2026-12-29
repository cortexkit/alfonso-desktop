//! While a paired computer's link is being made, writes stay local to the
//! window. An open control also stops referring to a holder that moved.

use alfonso_core::gate::Gate;

use super::super::{click, running_composer, settle};
use super::*;

#[test]
fn a_hold_after_a_move_goes_to_the_holder_only_after_a_fresh_press() {
    use alfonso_core::dnd::HoldKind;
    use alfonso_core::wire::dnd::Change;

    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let shed = computer(&[&agent]);
    let method = "dnd.set";
    workshop.refuse_when(
        method,
        json!({}),
        br#"{"code":"agent_move_released","message":"Left"}"#,
    );
    shed.reply(method, br#"{"result":{"ok":true}}"#);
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
    });
    let show_hold = |w: &mut Paired| {
        w.rt.update(|s, tx| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            crate::shell::rail_hold_times(s, &agent, HoldKind::DoNotDisturb, [160., 120.], tx);
        });
        let label = alfonso_core::menus::hold_times(
            HoldKind::DoNotDisturb,
            "",
            w.rt.state.model.now,
            w.rt.state.zone(),
        );
        let label = label
            .iter()
            .find_map(|row| match row {
                alfonso_core::menus::Row::Command((when, Change::Set(None))) => {
                    Some(when.label(HoldKind::DoNotDisturb))
                }
                _ => None,
            })
            .expect("Do not disturb until turned off");
        let rect = |rt: &Runtime<App>| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.role == "menuitem" && e.label.as_deref() == Some(label))
                .map(|el| el.rect)
        };
        w.until("the picked hold", |rt| rect(rt).is_some());
        let rect = rect(&w.rt).unwrap();
        click(&mut w.rt, rect);
    };
    show_hold(&mut w);
    w.until("the first holder’s refusal", |rt| {
        rt.state.data.dnd_refusals(&agent).iter().any(|refused| {
            rt.state.model.agent(&agent).is_some_and(|agent| {
                rt.state
                    .data
                    .dnd_refusal_words(agent, refused)
                    .ends_with("has moved to another computer.")
            })
        })
    });
    assert_eq!(workshop.answered(method), 1);
    w.hold_elsewhere(
        &agent,
        &[
            (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
            (SHED, SHED_BOX, Some(&shed)),
        ],
        (SHED_BOX, "Shed"),
    );
    w.until("the new holder", |rt| {
        rt.state.data.write_place(&agent).fingerprint() == Some(SHED)
    });
    assert_eq!(shed.answered(method), 0);
    w.rt.frame(1.);
    show_hold(&mut w);
    w.until("one write at Shed", |_| shed.answered(method) == 1);
    let change = shed.asked().into_iter().find(|call| call.write).unwrap();
    assert_eq!(change.params, Change::Set(None).params(&agent));
    assert_eq!(workshop.answered(method), 1);
    assert!(w.here.asked().iter().all(|call| !call.write));
}

/// Moves the Alfonso to the workshop while the window is open, as its place
/// changing on a paired computer does. `chat` is the session the workshop
/// names as its home, where the test shows one.
fn move_to_the_workshop(rt: &mut Runtime<App>, agent: &str, chat: Option<&Key>) {
    let workshop = Recorder::new();
    let (id, link, shown) = (agent.to_owned(), workshop.link(), chat.cloned());
    rt.update(move |s, _| {
        s.data
            .links
            .stand_in(&[(WORKSHOP, WORKSHOP_BOX)], [(WORKSHOP.into(), Some(link))]);
        let place = crate::source::reach::tests::elsewhere(&id, WORKSHOP_BOX, "Workshop");
        s.data.places.by_agent.insert(id.clone(), place);
        s.data.decide_for_test(&id);
        if let Some(shown) = &shown {
            s.data.scene_head(&id, shown);
        }
    });
    settle(rt, 3);
    assert!(rt.state.data.elsewhere(agent), "the Fonso moved");
}

fn stop_everything_is_open(rt: &Runtime<App>) -> bool {
    matches!(
        *rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::StopEverything(_))
    )
}

/// A dialog that acts on an Alfonso cannot survive a change of destination.
#[test]
fn stop_everything_closes_when_its_alfonso_moves_to_another_computer() {
    let (mut rt, agent, chat) = running_composer();
    let id = agent.clone();
    rt.update(move |s, _| {
        crate::dialog::stop_everything::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id,
        )
    });
    settle(&mut rt, 3);
    assert!(stop_everything_is_open(&rt));
    move_to_the_workshop(&mut rt, &agent, Some(&chat));
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "Stop everything stayed open"
    );
    assert_eq!(crate::gate::take_authorized(), []);
}

/// Another Alfonso's move closes nothing.
#[test]
fn a_move_leaves_another_alfonsos_dialog_open() {
    let (mut rt, agent, _) = running_composer();
    let other = rt
        .state
        .model
        .agents
        .iter()
        .map(|one| one.id.clone())
        .find(|id| *id != agent)
        .expect("a second Fonso");
    let id = agent.clone();
    rt.update(move |s, _| {
        crate::dialog::stop_everything::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id,
        )
    });
    settle(&mut rt, 3);
    assert!(stop_everything_is_open(&rt));
    move_to_the_workshop(&mut rt, &other, None);
    assert!(
        stop_everything_is_open(&rt),
        "another Fonso's move closed the dialog"
    );
}
