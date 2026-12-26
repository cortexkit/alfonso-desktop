//! The model line beside Send while another model answers for the plan's
//! (as Occipital's recorded samples in
//! `fixtures/phone-reader-fallback-round-v2` serve it), drawn in a window.
//! The line names the model answering, with the Fallback badge and none of
//! the plan's effort. The round is explained on hover and on keyboard focus,
//! and Escape puts the explanation away. The box's controls stay whole at
//! a narrow width, and the plan's own line comes back once the session's
//! facts say the round ended. Each window keeps its own explanation, and
//! one session's round never shows on another session's line.

use alfonso_core::wire::transcript::Key as ChatKey;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{rect_of, settle, window_of};
use crate::chat::scenes::{self, Round};
use crate::chat::served::Served;
use crate::state::App;

const ANSWERING: &str = "Claude Opus 4.8";
const PLAN: &str = "Claude Opus 5.5 \u{b7} xhigh";
const HEADING: &str = "Claude Opus 4.8 is answering for now";
const REFUSED: &str = "Claude Opus 5.5 refused a request. The plan hasn\u{2019}t changed.";
const UNKNOWN: &str = "The plan still uses Claude Opus 5.5.";
const LABEL: &str = "Fallback: Claude Opus 4.8. Choose the plan\u{2019}s model.";

/// The recorded session the scenes put the chat in.
fn session() -> ChatKey {
    ("broca".into(), "alfonso:s1".into())
}

/// The recorded idle round, standing in for the scenes' plan.
fn round() -> Value {
    json!({
        "requested": "anthropic/claude-opus-5-5", "answered": "anthropic/claude-opus-4-8",
        "sinceMs": 1_800_000_000_000_u64, "until": "idle",
        "untilMs": 1_800_000_300_000_u64, "category": "cyber", "remainingReplies": 9,
    })
}

/// [`round`] with `change` made to it.
fn round_with(change: fn(&mut Value)) -> Value {
    let mut round = round();
    change(&mut round);
    round
}

/// The chat of the scenes, for a test that has its watch tell something.
fn served(rt: &mut Runtime<App>, chat: &ChatKey, round: Value) -> Served {
    let (chat, mut told) = (chat.clone(), None);
    rt.update(|s, _| {
        let agent = shown(s);
        let page = json!({"messages": [], "fallback": round});
        told = Some(Served::new(s, &agent, &chat, &page));
    });
    told.unwrap()
}

/// The Alfonso the scenes show: the rail's first.
fn shown(s: &App) -> String {
    crate::rail::order(&s.model, None)[0].id.clone()
}

fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    element(rt, key).and_then(|e| e.text)
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// The explanation card, wherever its pane puts it.
fn card(rt: &Runtime<App>) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| {
        !e.exiting
            && e.key
                .as_deref()
                .is_some_and(|key| key.ends_with("-model-fallback-card"))
    })
}

/// Draws frames until `drawn` holds, for at most a second of frames.
fn until(rt: &mut Runtime<App>, drawn: impl Fn(&Runtime<App>) -> bool) -> bool {
    for _ in 0..60 {
        if drawn(rt) {
            return true;
        }
        rt.frame(1. / 60.);
    }
    drawn(rt)
}

fn words(rt: &Runtime<App>) -> Option<String> {
    text_of(rt, "model-words")
}

/// A window `size` big on a fallback round scene, once its line is drawn.
fn round_window(size: (f32, f32), scene: Round, narrow: bool) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(move |s, _| scenes::fallback_round(s, scene, narrow));
    let expected = if scene == Round::Plan {
        PLAN
    } else {
        ANSWERING
    };
    assert!(
        until(&mut rt, |rt| words(rt).as_deref() == Some(expected)),
        "the line names {expected}, not {:?}",
        words(&rt)
    );
    settle(&mut rt, 4);
    rt
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 2);
}

fn keyboard_at(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn hover(rt: &mut Runtime<App>, [x, y, w, h]: [f32; 4]) {
    rt.pointer_move(x + w / 2., y + h / 2.);
    settle(rt, 2);
}

fn hover_away(rt: &mut Runtime<App>) {
    rt.pointer_move(2., 2.);
    settle(rt, 2);
}

fn inside(outer: [f32; 4], inner: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
        && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

/// The chat says that `round` is in force now, or none.
fn facts_say(rt: &mut Runtime<App>, chat: &mut Served, round: Value) {
    rt.update(|s, _| chat.stands(s, json!({"fallback": round})));
}

/// The line names the model answering, then the badge, at both of the
/// reference's widths: with the provider's name beside the chat alone at
/// 1280, without it beside the chat and its board at 980. None of the
/// plan's effort shows, and its spoken label says what a press does.
#[test]
fn the_line_names_the_model_answering_with_its_badge_and_none_of_the_plans_effort() {
    for (size, narrow, provider) in [((1280., 800.), false, true), ((980., 640.), true, false)] {
        let rt = round_window(size, Round::Active, narrow);
        let at = format!("{size:?}");
        let line = element(&rt, "model").expect("the model line");
        assert_eq!(line.label.as_deref(), Some(LABEL), "{at}");
        assert_eq!(line.role, "button", "{at}");
        let badge = element(&rt, "model-fallback").expect("the badge");
        assert!(
            inside(line.rect, badge.rect),
            "{at}: the badge is on the line"
        );
        let tag = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some("Fallback"))
            .expect("the badge's word");
        assert!(
            !tag.text_cut && tag.visible == tag.rect,
            "{at}: whole badge"
        );
        let name = element(&rt, "model-words").unwrap();
        assert!(!name.text_cut, "{at}: the name has room");
        assert!(
            name.rect[0] + name.rect[2] <= badge.rect[0],
            "{at}: the badge follows the name"
        );
        assert_eq!(
            text_of(&rt, "model-provider").is_some(),
            provider,
            "{at}: the provider's name shows only with room for it"
        );
        assert!(
            rect_of(&rt, "model-mark").is_some(),
            "{at}: Anthropic's mark"
        );
        assert!(
            !rt.elements()
                .iter()
                .any(|e| e.text.as_deref().is_some_and(|t| t.contains("xhigh"))),
            "{at}: the plan's effort is not the answering model's"
        );
        let send = rect_of(&rt, "send").unwrap();
        assert!(
            line.rect[0] + line.rect[2] <= send[0],
            "{at}: Send stands clear"
        );
        assert!(card(&rt).is_none(), "{at}: nothing explains it unasked");
    }
}

/// The pointer resting on the line brings up the explanation over it, in
/// the reference's words; Escape puts it away and does nothing else, until
/// the pointer comes back. If the runner retries the original model and
/// gives no reason for the switch, the explanation must not invent one.
#[test]
fn the_pointer_brings_up_the_explanation_and_escape_puts_it_away() {
    let mut rt = round_window((980., 640.), Round::Active, true);
    let mut chat = served(&mut rt, &session(), round());
    let line = rect_of(&rt, "model").unwrap();
    hover(&mut rt, line);
    assert!(until(&mut rt, |rt| card(rt).is_some()), "hover explains");
    assert!(shows(&rt, HEADING) && shows(&rt, REFUSED));
    assert!(!rt.elements().iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|t| t.contains("cyber") || t.contains("minute"))
    }));
    let drawn = card(&rt).unwrap().rect;
    assert!(
        (drawn[0] - line[0]).abs() <= 1.,
        "the card starts where the line does"
    );
    assert!(
        drawn[1] + drawn[3] <= line[1] - 4.,
        "the card stands above the line"
    );
    let focus = keyboard_at(&rt);
    press(&mut rt, Key::Escape, Mods::default());
    let agent = shown(&rt.state);
    assert!(
        card(&rt).is_none(),
        "Escape puts it away: keyboard at {focus:?}, held {:?}",
        rt.state
            .chat_editor(crate::state::FIRST, &agent)
            .and_then(|own| own.model_help.clone())
    );
    assert_eq!(keyboard_at(&rt), focus, "and does nothing else");
    rt.frame(1. / 60.);
    assert!(card(&rt).is_none(), "it stays away while the pointer rests");
    hover_away(&mut rt);
    hover(&mut rt, line);
    assert!(until(&mut rt, |rt| card(rt).is_some()), "a fresh hover");
    // Facts that only count down the replies left are the same round, so
    // its explanation stays up.
    let fewer = round_with(|round| round["remainingReplies"] = json!(8));
    facts_say(&mut rt, &mut chat, fewer);
    settle(&mut rt, 2);
    assert!(card(&rt).is_some(), "the same round keeps its explanation");
    hover_away(&mut rt);
    assert!(until(&mut rt, |rt| card(rt).is_none()), "leaving hides it");

    let unknown = round_with(|round| round["category"] = Value::Null);
    facts_say(&mut rt, &mut chat, unknown);
    hover(&mut rt, line);
    assert!(until(&mut rt, |rt| shows(rt, UNKNOWN)));
    assert!(shows(&rt, HEADING) && !shows(&rt, REFUSED));
}

/// Keyboard focus on the line brings up the same explanation at once;
/// Escape puts it away and leaves the keyboard on the line, and a fresh
/// focus brings it back. Return still opens the plan's picker. The window's
/// Tab moves between panes, so the keyboard's focus arrives here as Rune
/// gives it, with its ring, and the keys pressed after are real ones.
#[test]
fn keyboard_focus_brings_up_the_explanation_and_escape_puts_it_away() {
    let mut rt = round_window((1280., 800.), Round::Active, false);
    let focus = |rt: &mut Runtime<App>, key: &'static str| {
        rt.update(move |_, tx| tx.focus(key, true));
        settle(rt, 2);
        assert_eq!(
            keyboard_at(rt).as_deref(),
            Some(key),
            "{key} takes the keyboard"
        );
    };
    focus(&mut rt, "model");
    assert!(until(&mut rt, |rt| card(rt).is_some()), "focus explains");
    assert!(shows(&rt, HEADING) && shows(&rt, REFUSED));
    press(&mut rt, Key::Escape, Mods::default());
    assert!(card(&rt).is_none(), "Escape puts it away");
    assert_eq!(keyboard_at(&rt).as_deref(), Some("model"), "focus stays");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(card(&rt).is_none(), "a second Escape brings nothing back");
    focus(&mut rt, "attach");
    assert!(card(&rt).is_none());
    focus(&mut rt, "model");
    assert!(until(&mut rt, |rt| card(rt).is_some()), "a fresh focus");
    press(&mut rt, Key::Enter, Mods::default());
    assert!(
        matches!(
            *rt.state.windows.first().dialog,
            Some(crate::dialog::Dialog::Model(_))
        ),
        "Return opens the model picker"
    );
    assert!(
        card(&rt).is_none(),
        "the picker takes the explanation's place"
    );
    let held = rt
        .state
        .data
        .details
        .by_agent
        .get(&shown(&rt.state))
        .and_then(|details| details.head.as_ref())
        .map(|(_, plan)| (plan.model.clone(), plan.variant.clone()));
    assert_eq!(
        held,
        Some(("claude-opus-5-5".into(), Some("xhigh".into()))),
        "the plan is the plan's"
    );
}

/// Once the round ends, its explanation is gone for good: Escape is the
/// rest of the window's again, though the line had the keyboard's focus
/// when the round ended.
#[test]
fn a_finished_round_cannot_take_escape_away_from_the_rest_of_the_window() {
    let mut rt = round_window((1280., 800.), Round::Active, false);
    let mut chat = served(&mut rt, &session(), round());
    rt.update(|_, tx| tx.focus("model", true));
    assert!(until(&mut rt, |rt| card(rt).is_some()));
    facts_say(&mut rt, &mut chat, Value::Null);
    assert!(until(&mut rt, |rt| words(rt).as_deref() == Some(PLAN)
        && card(rt).is_none()));
    settle(&mut rt, 3);
    let mut took_escape = None;
    rt.update(|s, tx| {
        took_escape = Some(crate::chat::fallback::escape_key(
            s,
            &KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            },
            tx,
        ));
    });
    assert_eq!(
        took_escape,
        Some(false),
        "an invisible explanation took Escape"
    );
}

/// A round that ends while the pointer rests on its line takes its
/// explanation with it, so the next round brings none up until the
/// pointer comes back.
#[test]
fn a_new_round_does_not_inherit_the_last_rounds_hover() {
    let mut rt = round_window((980., 640.), Round::Active, true);
    let mut chat = served(&mut rt, &session(), round());
    let model = rect_of(&rt, "model").unwrap();
    hover(&mut rt, model);
    assert!(until(&mut rt, |rt| card(rt).is_some()));
    facts_say(&mut rt, &mut chat, Value::Null);
    assert!(until(&mut rt, |rt| words(rt).as_deref() == Some(PLAN)
        && card(rt).is_none()));
    hover_away(&mut rt);
    facts_say(&mut rt, &mut chat, round());
    assert!(until(&mut rt, |rt| words(rt).as_deref() == Some(ANSWERING)));
    settle(&mut rt, 2);
    assert!(
        card(&rt).is_none(),
        "a new round restored a hover after the pointer left"
    );
    let model = rect_of(&rt, "model").unwrap();
    hover(&mut rt, model);
    assert!(until(&mut rt, |rt| card(rt).is_some()));
}

/// Once the session's facts say no round is in force, the plan's own line
/// is back, effort and label with it, and nothing of the round stays. A
/// round read for the plan before it changed shows nothing on the new
/// plan's line.
#[test]
fn the_plans_line_comes_back_when_the_facts_end_the_round_or_the_plan_changes() {
    let mut rt = round_window((1280., 800.), Round::Explain, false);
    let mut chat = served(&mut rt, &session(), round());
    assert!(card(&rt).is_some());
    facts_say(&mut rt, &mut chat, Value::Null);
    assert!(until(&mut rt, |rt| words(rt).as_deref() == Some(PLAN)));
    assert!(element(&rt, "model-fallback").is_none(), "the badge goes");
    assert!(card(&rt).is_none(), "and its explanation");
    assert!(!shows(&rt, "Fallback"));
    assert_eq!(
        element(&rt, "model").unwrap().label.as_deref(),
        Some(alfonso_core::panes::model_dialog::CHAT_LABEL)
    );

    facts_say(&mut rt, &mut chat, round());
    assert!(until(&mut rt, |rt| words(rt).as_deref() == Some(ANSWERING)));
    rt.update(|s, _| {
        let agent = shown(s);
        let details = s.data.details.by_agent.get_mut(&agent).unwrap();
        details.head.as_mut().unwrap().1.model = "claude-sonnet-5".into();
    });
    assert!(until(&mut rt, |rt| words(rt).as_deref()
        == Some("Claude Sonnet 5 \u{b7} xhigh")));
    assert!(element(&rt, "model-fallback").is_none());
}

/// A round is its session's: a chat that moves to another session shows
/// none until that session's own facts say, and the old round's
/// explanation goes with it. Two windows on one chat show the same round,
/// each with its own explanation.
#[test]
fn a_round_stays_with_its_session_and_each_window_explains_it_on_its_own() {
    let mut rt = round_window((1280., 800.), Round::Active, false);
    crate::windows::let_tests_open_windows();
    rt.update(crate::windows::new_window);
    let b = rt.shared_window_keys()[0].to_owned();
    let b_draws = |rt: &mut Runtime<App>| {
        rt.with_window(&b, |window| {
            settle(window, 3);
            (words(window), card(window).is_some())
        })
        .expect("B is open")
    };
    assert_eq!(b_draws(&mut rt), (Some(ANSWERING.into()), false));
    let line = rect_of(&rt, "model").unwrap();
    hover(&mut rt, line);
    assert!(until(&mut rt, |rt| card(rt).is_some()));
    assert_eq!(
        b_draws(&mut rt),
        (Some(ANSWERING.into()), false),
        "B has its own pointer"
    );
    hover_away(&mut rt);
    // The keyboard brings the explanation up in A before the chat moves.
    rt.update(|_, tx| tx.focus("model", true));
    assert!(until(&mut rt, |rt| card(rt).is_some()));

    // The chat moves to another session of the same plan: the old
    // session's round goes, and its explanation with it.
    let other: ChatKey = ("broca".into(), "alfonso:s2".into());
    let mut chat = served(&mut rt, &other, Value::Null);
    assert!(until(&mut rt, |rt| words(rt).as_deref() == Some(PLAN)));
    assert!(card(&rt).is_none());
    assert_eq!(b_draws(&mut rt).0.as_deref(), Some(PLAN));
    facts_say(&mut rt, &mut chat, round());
    assert!(until(&mut rt, |rt| words(rt).as_deref() == Some(ANSWERING)));
    settle(&mut rt, 2);
    assert!(
        card(&rt).is_none(),
        "the new session's round waits for a fresh focus"
    );
    assert_eq!(b_draws(&mut rt).0.as_deref(), Some(ANSWERING));
    rt.update(|_, tx| tx.focus("attach", true));
    settle(&mut rt, 2);
    rt.update(|_, tx| tx.focus("model", true));
    assert!(until(&mut rt, |rt| card(rt).is_some()), "a fresh focus");
}

/// At a narrow width with long names, the provider's name goes first and
/// the model's name gives way; the badge, Send, the paperclip and the plan
/// change's mark stay whole.
#[test]
fn long_names_give_way_and_the_box_keeps_its_controls_at_a_narrow_width() {
    let mut rt = window_of((470., 720.));
    rt.update(|s, _| {
        scenes::fallback_round(s, Round::Long, false);
        let agent = shown(s);
        if let Some(own) = s.chat_box_mut(crate::state::FIRST, &agent) {
            own.model_help = None;
        }
        if let Some(row) = s.model.agents.iter_mut().find(|a| a.id == agent) {
            row.plan = Some(alfonso_core::wire::plan_change::Waiting {
                pending: 3,
                pending_generation: None,
                apply_mode: None,
                since_ms: None,
                applies: None,
                model_change: Some(false),
                internal_only: None,
            });
        }
    });
    assert!(until(&mut rt, |rt| element(rt, "model-fallback").is_some()));
    settle(&mut rt, 6);
    let line = element(&rt, "model").unwrap();
    let name = element(&rt, "model-words").unwrap();
    assert!(name.truncate && name.text_cut, "the long name gives way");
    assert!(
        text_of(&rt, "model-provider").is_none(),
        "the provider goes first"
    );
    let badge = element(&rt, "model-fallback").unwrap();
    assert!(inside(line.rect, badge.rect));
    let tag = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some("Fallback"))
        .unwrap();
    assert!(
        !tag.text_cut && tag.visible == tag.rect,
        "the badge stays whole"
    );
    let send = rect_of(&rt, "send").unwrap();
    let attach = element(&rt, "attach").expect("the paperclip");
    assert!(attach.visible == attach.rect, "the paperclip stays whole");
    assert!(attach.rect[0] + attach.rect[2] <= line.rect[0]);
    let plan = element(&rt, "plan-mark").expect("the plan change's mark");
    assert!(plan.rect[2] > 0. && plan.rect[0] >= line.rect[0] + line.rect[2]);
    let mut after = plan.rect[0] + plan.rect[2];
    if let Some(mic) = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with("-microphone")))
    {
        assert!(
            mic.rect[0] >= after && mic.visible == mic.rect,
            "the microphone"
        );
        after = mic.rect[0] + mic.rect[2];
    }
    assert!(send[0] >= after, "Send stands clear");
    assert!(send[0] + send[2] <= 470., "Send stays in the window");
}
