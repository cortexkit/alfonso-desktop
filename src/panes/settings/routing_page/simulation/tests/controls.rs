//! What each control asks, by pointer, by key and by a screen reader.

use rune::accesskit::{Action, ActionData};

use super::*;

/// The values of the one job asked about now, which is then answered with
/// the sample's reply.
#[track_caller]
fn asks(rt: &mut Runtime<App>) -> (Value, Value) {
    let asked = answered(rt, &sample(SIMULATE));
    (asked["iq"].clone(), asked["eq"].clone())
}

fn values(iq: u32, eq: u32) -> (Value, Value) {
    (json!(iq), json!(eq))
}

#[test]
fn the_sliders_follow_keys_and_a_screen_reader() {
    let mut rt = shown_tab();
    let iq = part(&rt, Scale::Iq.part());
    let eq = part(&rt, Scale::Eq.part());
    assert_eq!(
        spoken(&rt, &iq),
        ("IQ, how hard the problem is".into(), Some("70".into()))
    );
    for (slider, key, then) in [
        (&iq, Key::Right, values(71, 20)),
        (&iq, Key::Left, values(70, 20)),
        (&iq, Key::PageUp, values(80, 20)),
        (&iq, Key::End, values(100, 20)),
        (&eq, Key::Up, values(100, 21)),
        (&eq, Key::Home, values(100, 0)),
    ] {
        focus(&mut rt, slider);
        push(&mut rt, key.clone());
        assert_eq!(asks(&mut rt), then, "{key:?}");
    }
    // The end stays the end, and nothing new is asked.
    push(&mut rt, Key::Left);
    assert_eq!(jobs(&mut rt), []);
    let value = Some(ActionData::NumericValue(37.));
    assert!(rt.accessibility_action(&iq, Action::SetValue, value));
    settle(&mut rt, 3);
    assert_eq!(asks(&mut rt), values(37, 0));
    assert_eq!(spoken(&rt, &iq).1.as_deref(), Some("37"));
}

/// Every value under the pointer is asked about while no other request is
/// out. Escape goes back to the job from before the drag.
#[test]
fn a_drag_of_a_slider_can_be_taken_back() {
    let mut rt = shown_tab();
    let [x, y, w, h] = rect_of(&rt, &part(&rt, Scale::Iq.part())).unwrap();
    // The knob is 20 points across.
    let place = |value: f32| (x + 10. + value / 100. * (w - 20.), y + h / 2.);
    let go = |rt: &mut Runtime<App>, value: f32| {
        let (x, y) = place(value);
        rt.pointer_move(x, y);
        settle(rt, 3);
    };
    let (from_x, from_y) = place(70.);
    rt.pointer_move(from_x, from_y);
    rt.pointer_down(from_x, from_y);
    go(&mut rt, 80.);
    assert_eq!(asks(&mut rt), values(80, 20));
    go(&mut rt, 40.);
    assert_eq!(asks(&mut rt), values(40, 20));
    rt.key(rune::KeyEvent::from(Key::Escape));
    settle(&mut rt, 3);
    assert_eq!(at(&rt), point(70, 20));
    assert_eq!(asks(&mut rt), values(70, 20));
    rt.pointer_up(from_x, from_y);
    settle(&mut rt, 3);
    assert_eq!(jobs(&mut rt), []);

    rt.pointer_move(from_x, from_y);
    rt.pointer_down(from_x, from_y);
    go(&mut rt, 55.);
    let (x, y) = place(55.);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(asks(&mut rt), values(55, 20));
    // The drag has ended, so Escape takes nothing back any more.
    push(&mut rt, Key::Escape);
    assert_eq!(at(&rt), point(55, 20));
}

#[test]
fn an_example_sets_both_scales() {
    let mut rt = shown_tab();
    let sent = [(30, 0), (70, 0), (90, 10), (45, 80), (80, 60)];
    for (example, (iq, eq)) in sent.into_iter().enumerate() {
        let key = part(&rt, &example_part(example));
        click_on(&mut rt, &key);
        assert_eq!(asks(&mut rt), values(iq, eq));
    }
    let key = part(&rt, &example_part(0));
    focus(&mut rt, &key);
    push(&mut rt, Key::Enter);
    assert_eq!(asks(&mut rt), values(30, 0));
}

#[test]
fn the_map_takes_a_click_a_drag_and_the_arrow_keys() {
    let mut rt = shown_tab();
    let map = part(&rt, MAP);
    let said = |rt: &Runtime<App>| spoken(rt, &part(rt, MAP)).1.unwrap();
    assert_eq!(spoken(&rt, &map).0, words::MAP_SPOKEN);
    assert_eq!(said(&rt), "IQ 70, EQ 20: GPT-6.2 Sol (OpenAI)");

    let (x, y) = on_map(&rt, 18, 0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(said(&rt), "IQ 90, EQ 0: —", "nobody is named yet");
    let mut opus = sample(SIMULATE);
    opus["pick"]["model"] = json!("anthropic/claude-opus-5-6");
    let asked = answered(&mut rt, &opus);
    assert_eq!((&asked["iq"], &asked["eq"]), (&json!(90), &json!(0)));
    assert_eq!(said(&rt), "IQ 90, EQ 0: Claude Opus 5.6");

    // The click left the keyboard on the map.
    assert_eq!(focused(&rt).as_ref(), Some(&map));
    for (key, then) in [
        (Key::Right, values(95, 0)),
        (Key::Right, values(100, 0)),
        (Key::Up, values(100, 5)),
        (Key::Left, values(95, 5)),
        (Key::Down, values(95, 0)),
    ] {
        push(&mut rt, key.clone());
        assert_eq!(asks(&mut rt), then, "{key:?}");
    }
    push(&mut rt, Key::Down);
    assert_eq!(jobs(&mut rt), [], "it stays inside the map");
    assert!(rt.accessibility_action(&map, Action::Decrement, None));
    settle(&mut rt, 3);
    assert_eq!(asks(&mut rt), values(90, 0));

    let (x, y) = on_map(&rt, 2, 10);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(&mut rt, 3);
    assert_eq!(asks(&mut rt), values(10, 50));
    let (x, y) = on_map(&rt, 6, 20);
    rt.pointer_move(x, y);
    settle(&mut rt, 3);
    assert_eq!(asks(&mut rt), values(30, 100));
    rt.key(rune::KeyEvent::from(Key::Escape));
    settle(&mut rt, 3);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(asks(&mut rt), values(90, 0));
}

#[test]
fn a_plan_can_be_pretended_out_of_quota_and_back() {
    let mut rt = shown_tab();
    rt.update(|s, _| put(s, s.windows.first_id(), |view| view.iq = 90.into()));
    settle(&mut rt, 3);
    answered(&mut rt, &sample(SIMULATE));
    let plan = part(&rt, &plan_part("anthropic"));
    let checked = |rt: &Runtime<App>| {
        let tree = rt.accessibility_tree();
        let mut nodes = tree.nodes.iter();
        let node = nodes.find(|(_, node)| node.author_id() == Some(plan.as_str()));
        node.unwrap().1.toggled() == Some(rune::accesskit::Toggled::True)
    };
    assert!(!checked(&rt));
    click_on(&mut rt, &plan);
    assert!(checked(&rt));
    let asked = answered(&mut rt, &sample(OUT));
    assert_eq!(asked, sample(REQUEST_OUT)["params"]);
    push(&mut rt, Key::Enter);
    assert!(!checked(&rt));
    assert_eq!(one_job(&mut rt).2["out_of_quota"], Value::Null);
}

/// The window keeps its job while it shows another tab, but not a drag.
#[test]
fn leaving_the_tab_keeps_the_job_and_ends_a_drag() {
    let mut view = View {
        task: Some(SUMMARY.into()),
        iq: 40.into(),
        out_of_quota: vec!["openai".into()],
        ..View::default()
    };
    let kept = view.clone();
    view.leave();
    assert_eq!(view, kept);
    view.dragged_from = Some((40.into(), 20.into()));
    (view.iq, view.eq) = point(95, 60);
    view.leave();
    assert_eq!(view, kept);
}
