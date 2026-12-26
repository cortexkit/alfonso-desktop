use alfonso_core::wire::{Link, outbox::SendState};
use rune::ElementInfo;

use super::*;
use crate::chat::scenes::REFUSED_CHAT_ID;
use crate::module_health::DOCTOR_BUTTON;

const CALL: &str = "Call the doctor";
/// The message that was refused, which each of its buttons names.
const REFUSED_WORDS: &str = "Did the printer script keep the old slips beside the new ones?";
const CHAT_CALL: &str = "sent-call-doctor-sample-refusal";

fn scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let (_, show) = crate::SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap();
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        show(s);
    });
    settle(&mut rt, 5);
    rt
}

fn element(rt: &Runtime<App>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn chat(rt: &Runtime<App>) -> (u64, String) {
    let (pane, _) = rt
        .state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, c)| c.is_chat())
        .unwrap();
    let agent = rt.state.data.outbox.get(REFUSED_CHAT_ID).unwrap().agent;
    (pane, agent)
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn ring_call(rt: &mut Runtime<App>, pane: u64, agent: &str) {
    rt.update(|s, tx| {
        s.pick_chat_ring(tx.window_key(), pane, agent, Some(CHAT_CALL.into()));
        tx.focus(pane_key(pane), false);
    });
    settle(rt, 3);
}

fn assert_doctor_without_children(rt: &Runtime<App>) {
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::Doctor(_))
    ));
    assert!(
        rt.state.data.doctor.is_none(),
        "opened a live or recorded check"
    );
    assert!(
        rt.state.data.doctor_talk.is_none(),
        "opened a live or recorded talk"
    );
    assert_eq!(rt.state.doctor_check.live_attempts, 0);
    assert_eq!(rt.state.doctor_check.recording_requests, 0);
    assert!(rt.state.doctor_check.agent.invocation.is_none());
    assert!(
        crate::gate::take_attempted().is_empty(),
        "looking at the doctor asked the input gate"
    );
}

fn contains_words(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().iter().filter(|e| !e.exiting).any(|e| {
        e.text.as_ref().is_some_and(|text| text.contains(words))
            || e.label.as_ref().is_some_and(|label| label.contains(words))
    })
}

#[test]
fn doctor_offers_chat_choices_are_ordered_and_fit_the_narrow_pane() {
    for (scene_name, size) in [
        ("chat-refused-doctor", (1400., 1000.)),
        ("chat-refused-doctor-narrow", (900., 700.)),
    ] {
        let rt = scene(scene_name, size);
        let buttons = [
            element(&rt, CHAT_CALL),
            element(&rt, "sent-edit-sample-refusal"),
            element(&rt, "sent-delete-sample-refusal"),
        ];
        assert_eq!(
            buttons.each_ref().map(|e| e.label.clone().unwrap()),
            [CALL, "Edit", "Delete"].map(|words| format!("{words}: {REFUSED_WORDS}"))
        );
        for e in &buttons {
            assert_eq!(e.role, "button");
            assert!(
                e.visible[2] >= e.rect[2] - 0.5 && e.visible[3] >= e.rect[3] - 0.5,
                "{scene_name} clips button {e:?}"
            );
        }
        if scene_name.ends_with("-narrow") {
            let status = element(&rt, "sent-state-sample-refusal");
            assert!(
                status.rect[1] < buttons[0].rect[1],
                "the choices did not wrap below the status"
            );
        }
        assert!(
            buttons
                .windows(2)
                .all(|pair| pair[0].rect[1] < pair[1].rect[1]
                    || (pair[0].rect[1] == pair[1].rect[1] && pair[0].rect[0] < pair[1].rect[0]))
        );
    }
}

#[test]
fn doctor_offers_nonfinal_chat_choices_are_unchanged() {
    use SendState::*;
    let mut rt = scene("chat-refused-doctor", (1400., 1000.));
    for (state, expected) in [
        // Refused for a reason waiting won't change: edited or deleted,
        // never sent again as it is.
        (NotSent("no link".into()), &["Edit", "Delete"][..]),
        (TryLater("busy".into()), &["Send again", "Discard"]),
        (Moving, &["Send again", "Edit", "Delete"]),
        (Elsewhere, &["Edit", "Delete"]),
        (Released(None), &["Edit", "Delete"]),
        (RunnerUnavailable, &["Send again", "Edit", "Delete"]),
        (TooManyFiles("too many files".into()), &[]),
    ] {
        rt.update(|s, _| {
            s.data.outbox.set_state(REFUSED_CHAT_ID, state);
        });
        settle(&mut rt, 4);
        let actions = rt
            .elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.role == "button"
                    && e.key.as_ref().is_some_and(|key| {
                        key.starts_with("sent-") && key.ends_with(REFUSED_CHAT_ID)
                    })
            })
            .filter_map(|e| e.label)
            .collect::<Vec<_>>();
        let expected: Vec<_> = expected
            .iter()
            .map(|words| format!("{words}: {REFUSED_WORDS}"))
            .collect();
        assert_eq!(actions, expected);
    }
}

#[test]
fn doctor_offers_module_words_never_reach_the_chat_or_doctor_tree() {
    let mut rt = scene("chat-refused-doctor", (1400., 1000.));
    let (pane, agent) = chat(&rt);
    let sent = rt.state.data.outbox.get(REFUSED_CHAT_ID).unwrap();
    let context = sent.refusal().unwrap().context();
    let module_message = context.message.unwrap();
    assert_eq!(module_message, "provider_error: attachment_unreadable");
    assert!(
        !contains_words(&rt, module_message),
        "the chat draws the raw module message"
    );
    ring_call(&mut rt, pane, &agent);
    let name = &rt.state.agent(&agent).unwrap().name;
    // The refusal was stamped by the wall clock and the window's day comes
    // from the model's clock, so it names its day when the two differ.
    let at = alfonso_core::model::written_at(
        i64::try_from(context.at_ms).unwrap(),
        rt.state.fleet_model().now,
        rt.state.zone(),
    );
    let called_from =
        format!("Called from your message to {name}, which this computer refused at {at}.");
    press(&mut rt, Key::Enter);
    assert_doctor_without_children(&rt);
    assert!(contains_words(&rt, &called_from), "missing {called_from}");
    assert!(
        !contains_words(&rt, module_message),
        "the doctor's tree draws the raw module message"
    );
    press(&mut rt, Key::Escape);
    assert_eq!(keyboard_at(&rt), Some(pane_key(pane)));
    let chat = rt
        .state
        .chat_reader(crate::state::FIRST, pane, &agent)
        .unwrap();
    assert_eq!(chat.ringed(), Some(CHAT_CALL));
    assert!(chat.ring_in_sight(CHAT_CALL, pane));
}

#[test]
fn doctor_offers_chat_reveals_its_choice_if_the_chat_scrolled_while_open() {
    let mut rt = scene("chat-refused-doctor-narrow", (900., 700.));
    let (pane, agent) = chat(&rt);
    ring_call(&mut rt, pane, &agent);
    press(&mut rt, Key::Enter);
    assert_doctor_without_children(&rt);
    rt.update(|_, tx| tx.scroll_to_y(format!("chat-{pane}"), 0.));
    settle(&mut rt, 4);
    assert!(
        !rt.state
            .chat_reader(crate::state::FIRST, pane, &agent)
            .unwrap()
            .ring_in_sight(CHAT_CALL, pane),
        "the chat did not move the choice out of sight"
    );
    press(&mut rt, Key::Escape);
    settle(&mut rt, 4);
    let chat = rt
        .state
        .chat_reader(crate::state::FIRST, pane, &agent)
        .unwrap();
    assert_eq!(chat.ringed(), Some(CHAT_CALL));
    assert!(chat.ring_in_sight(CHAT_CALL, pane));
}

#[test]
fn doctor_offers_chat_restores_the_message_box_if_the_refused_send_is_gone() {
    let mut rt = scene("chat-refused-doctor", (1400., 1000.));
    let (pane, agent) = chat(&rt);
    let call = element(&rt, CHAT_CALL).rect;
    click(&mut rt, call);
    settle(&mut rt, 4);
    assert_doctor_without_children(&rt);
    rt.update(|s, _| {
        s.data.outbox.discard(REFUSED_CHAT_ID);
    });
    settle(&mut rt, 3);
    let close = rect_of(&rt, crate::dialog::CLOSE_BUTTON).unwrap();
    click(&mut rt, close);
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().dialog.is_none());
    let words = crate::chat::composer::words_key(pane, &agent);
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.focused && !el.exiting && el.path.contains(&words)),
        "missing message box focus: {:?}",
        keyboard_at(&rt)
    );
}

#[test]
fn doctor_offers_notice_buttons_follow_tab_order_only_after_a_failed_try() {
    let connecting = scene("subconscious-connecting", (1400., 1000.));
    assert!(rect_of(&connecting, "connect-now").is_none());
    assert!(rect_of(&connecting, DOCTOR_BUTTON).is_none());

    let mut rt = scene("no-link-doctor", (1400., 1000.));
    let retry = element(&rt, "connect-now");
    let doctor = element(&rt, DOCTOR_BUTTON);
    assert_eq!(doctor.label.as_deref(), Some("Check this computer"));
    assert_eq!(retry.label.as_deref(), Some("Try now"));
    assert!(retry.rect[0] < doctor.rect[0]);
    assert_eq!(keyboard_at(&rt).as_deref(), Some("connect-now"));
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(DOCTOR_BUTTON));
    press(&mut rt, Key::Enter);
    assert_doctor_without_children(&rt);
    assert!(contains_words(
        &rt,
        "Called from the notice that Fonso can't reach CortexKit on this computer."
    ));
    press(&mut rt, Key::Escape);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(DOCTOR_BUTTON));
}

#[test]
fn doctor_offers_command_list_returns_to_the_pane_with_or_without_the_link() {
    for link in [
        Link::Unavailable("Couldn't connect".into()),
        Link::Connected {
            modules: 1,
            ready: 1,
        },
    ] {
        let mut rt = scene("chat-refused-doctor", (1400., 1000.));
        let (pane, _) = chat(&rt);
        rt.update(|s, tx| {
            *s.data.link = link;
            tx.focus(pane_key(pane), false);
        });
        settle(&mut rt, 3);
        assert_eq!(keyboard_at(&rt), Some(pane_key(pane)));
        press(&mut rt, Key::Command('k'));
        press(&mut rt, Key::Text("doctor".into()));
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.role == "option" && e.label.as_deref() == Some(CALL))
        );
        press(&mut rt, Key::Enter);
        assert_doctor_without_children(&rt);
        assert!(!contains_words(&rt, "Called from"));
        press(&mut rt, Key::Escape);
        assert_eq!(keyboard_at(&rt), Some(pane_key(pane)));
    }
}

#[test]
fn doctor_offers_open_builds_no_more_panes_than_an_ordinary_dialog() {
    let mut rt = scene("chat-refused-doctor", (1400., 1000.));
    let (pane, agent) = chat(&rt);
    ring_call(&mut rt, pane, &agent);
    let (ordinary, _) = pane_cells::panes_built(&mut rt, |rt| press(rt, Key::Command('k')));
    press(&mut rt, Key::Escape);
    let (doctor, cells) = pane_cells::panes_built(&mut rt, |rt| press(rt, Key::Enter));
    assert_doctor_without_children(&rt);
    assert!(
        doctor.iter().all(|pane| ordinary.contains(pane)),
        "doctor built {doctor:?}; commands built {ordinary:?}; written: {cells:?}"
    );
}
