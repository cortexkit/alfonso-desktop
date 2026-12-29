use super::*;
use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};
use alfonso_core::model::{AskKind, Model};
use alfonso_core::wire::snapshot;
use rune::Runtime;

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn picked(rt: &Runtime<App>) -> Option<usize> {
    rt.state
        .windows
        .first()
        .panes
        .needs
        .cursors
        .get(&2)
        .and_then(rules::State::index)
}

#[test]
fn the_live_asks_pane_draws_asks_only_and_keeps_rows_on_failure() {
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| crate::live_needs_scene(s));
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Deploy the release now?").is_some());
    assert!(top_of(&rt, "Approval").is_none());
    assert!(
        labelled(
            &rt,
            "“Office computer” wants to join your account. Answer in Computers ›"
        )
        .is_none()
    );
    assert!(top_of(&rt, "NOT FROM A FONSO · 4").is_some());
    assert!(top_of(&rt, "YOUR ACCOUNT · 2").is_none());
    rt.update(|s, _| {
        s.data.asks.apply(snapshot::Update::Failed(
            "Agent Coordination can’t be reached right now.".into(),
        ));
        *s.model = crate::source::model(&s.data, 45_000);
    });
    rt.frame(0.);
    assert!(top_of(&rt, "Deploy the release now?").is_some());
    assert!(top_of(&rt, "Agent Coordination can’t be reached right now.").is_none());
}

fn two_asks_groups(s: &mut App) {
    crate::live_needs_scene(s);
    s.model.asks.retain(|ask| ask.kind == AskKind::Ask);
    let first = s.model.agents[0].id.clone();
    let second = s.model.agents[1].id.clone();
    s.model.agents[0].pending = Some(105);
    for ask in &mut s.model.asks {
        ask.agent.clone_from(&first);
    }
    let base = s.model.asks[0].clone();
    for i in s.model.asks.len()..7 {
        let mut ask = base.clone();
        ask.id = format!("test-question-{i}");
        ask.q = format!("Question {i}?");
        ask.agent = if i < 5 { first.clone() } else { second.clone() };
        s.model.asks.push(ask);
    }
}

// In the grouped layout a group with more cards than fit across takes a
// second row, and the next group starts under that row, not over it. A row
// holds as many cards as core sized it for, edge to edge between the gutters.
#[test]
fn a_grouped_second_row_pushes_the_next_group_down_and_rows_fill_the_width() {
    let mut rt = window_of((1100., 820.));
    rt.update(|s, _| two_asks_groups(s));
    settle(&mut rt, 3);
    let pane = rect_of(&rt, &pane_key(2)).expect("the Needs pane");
    click(&mut rt, [pane[0] + 2., pane[1] + 2., 4., 4.]);
    press(&mut rt, Key::Text("c".into()));
    settle(&mut rt, 2);
    assert_eq!(
        rt.state.panes.needs.settings.layout,
        rules::NeedsLayout::Grouped
    );
    let card = |at: usize| rect_of(&rt, &format!("needs-card-2-{at}")).expect("a card");
    // Five asks in the first group, then two in the next group.
    let first = card(0);
    let across = (0..5).take_while(|&at| card(at)[1] == first[1]).count();
    assert!(
        (2..5).contains(&across),
        "the five asks take more than one row at this width, {across} across"
    );
    let last_ask = card(4);
    assert!(
        last_ask[1] > first[1],
        "the fifth ask stands on a later row"
    );
    let next = card(5);
    assert!(
        next[1] >= last_ask[1] + last_ask[3],
        "the next group starts under the asks' last row: {next:?} after {last_ask:?}"
    );
    let end = card(across - 1);
    let gutter = first[0] - pane[0];
    assert!(
        (pane[0] + pane[2] - (end[0] + end[2]) - gutter).abs() <= 1.5,
        "a full row reaches the far gutter: {end:?} in {pane:?}"
    );
    let under = card(across);
    assert!(
        (under[0] - first[0]).abs() < 0.1 && (under[2] - first[2]).abs() < 0.1,
        "a card on the second row lines up under the first: {under:?} under {first:?}"
    );
}

#[test]
fn needs_keys_follow_rows_into_the_next_column() {
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| two_asks_groups(s));
    settle(&mut rt, 3);
    let rect = rect_of(&rt, &pane_key(2)).expect("the Needs pane");
    click(&mut rt, [rect[0] + 2., rect[1] + 2., 4., 4.]);
    press(&mut rt, Key::Home);
    assert_eq!(picked(&rt), Some(0));
    press(&mut rt, Key::Text("j".into()));
    assert_eq!(picked(&rt), Some(1));
    press(&mut rt, Key::Right);
    assert_eq!(
        picked(&rt),
        Some(6),
        "right reaches the same row in the next column"
    );
    press(&mut rt, Key::Text("k".into()));
    assert_eq!(picked(&rt), Some(5));
    press(&mut rt, Key::End);
    assert_eq!(picked(&rt), Some(6));
    press(&mut rt, Key::Text("c".into()));
    assert_eq!(
        rt.state.panes.needs.settings.layout,
        rules::NeedsLayout::Grouped
    );
    assert_eq!(picked(&rt), None);
    let options = labelled(&rt, "Newest first").unwrap();
    click(&mut rt, options);
    assert_eq!(
        rt.state.panes.needs.settings.order,
        alfonso_core::model::NeedsOrder::NewestFirst
    );
    // End left the list scrolled to its far side, where the ask's card is
    // out of sight and a press at its place would land on another card.
    // Home brings the list back to its start.
    press(&mut rt, Key::Home);
    settle(&mut rt, 2);
    let view = rt.state.view_of(crate::state::FIRST).id.clone();
    let pane = rect_of(&rt, &pane_key(2)).expect("the Needs pane");
    let card = labelled(&rt, "Deploy the release now?").expect("the pinned ask remains a button");
    assert!(
        card[0] >= pane[0]
            && card[1] >= pane[1]
            && card[0] + card[2] <= pane[0] + pane[2]
            && card[1] + card[3] <= pane[1] + pane[3],
        "the ask's card is in sight before it is pressed: {card:?} in {pane:?}"
    );
    click(&mut rt, card);
    assert!(picked(&rt).is_some(), "pressing an ask picks it");
    assert!(
        matches!(
            *rt.state.windows.first().dialog,
            Some(crate::dialog::Dialog::Ask(_))
        ),
        "pressing an ask opens it; the view is {} and the card was at {card:?} in {pane:?}",
        rt.state.view_of(crate::state::FIRST).id
    );
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).id,
        view,
        "pressing an ask leaves the view"
    );
}

#[test]
fn asks_end_reveals_the_last_column_in_a_narrow_window() {
    let mut rt = window_of((520., 700.));
    rt.update(|s, tx| {
        two_asks_groups(s);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    let view = rect_of(&rt, &viewport(2)).unwrap();
    let key = card_key(2, 6);
    let right = view[0] + view[2];
    let card_right = |rt: &Runtime<App>| {
        let [x, _, width, _] = rect_of(rt, &key).unwrap();
        x + width
    };
    assert!(card_right(&rt) > right);
    press(&mut rt, Key::End);
    assert_eq!(picked(&rt), Some(6));
    assert!(
        card_right(&rt) <= right + 1.,
        "End reveals the last card horizontally"
    );
}

#[test]
fn the_last_question_can_leave_while_a_permission_still_waits() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| crate::live_needs_scene(s));
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Deploy the release now?").is_some());
    rt.update(|s, _| {
        s.data.asks.apply(snapshot::Update::All {
            rows: Vec::new(),
            at: None,
        });
        *s.model = crate::source::model(&s.data, 45_000);
    });
    settle(&mut rt, 3);
    assert!(!rt.state.data.approvals.cards.is_empty());
    assert!(top_of(&rt, "No open questions").is_some());
    assert!(top_of(&rt, &rules::no_questions().line).is_some());
    assert!(top_of(&rt, "Nothing waits on you").is_none());
}

#[test]
fn needs_distinguishes_unread_refused_and_empty_live_replies() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        crate::pane_alone(s, Component::Needs);
        *s.model = Model::live(0, Vec::new(), Default::default());
    });
    settle(&mut rt, 3);
    // The pane is tall, so an empty answer shows the title and line.
    let empty = rules::no_questions();
    assert!(top_of(&rt, "Reading…").is_some());
    assert!(top_of(&rt, &empty.title).is_none());
    rt.update(|s, _| {
        s.data.apply_asks(snapshot::Update::Failed(
            "Agent Coordination can’t be reached right now.".into(),
        ))
    });
    rt.frame(0.);
    assert!(top_of(&rt, "Agent Coordination can’t be reached right now.").is_some());
    assert!(top_of(&rt, &empty.title).is_none());
    rt.update(|s, _| {
        s.data.apply_asks(snapshot::Update::All {
            rows: Vec::new(),
            at: None,
        });
    });
    rt.frame(0.);
    assert!(top_of(&rt, &empty.title).is_some());
    assert!(top_of(&rt, &empty.line).is_some());
    assert!(top_of(&rt, "Reading…").is_none());
}
