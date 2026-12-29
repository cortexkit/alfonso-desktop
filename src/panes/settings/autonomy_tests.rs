//! The number Fonsos go by for unanswered questions on Agent
//! Coordination's Settings page, at Everywhere, a workspace and a project,
//! driven as the person drives it: the row's box, its slider by pointer,
//! keys and screen reader, its arrow, Review, Cancel and Approve. The
//! settings driver records every request instead of sending it, and no
//! settings file is read or written.

use alfonso_core::panes::autonomy_level::STOPS;
use alfonso_core::panes::settings::autonomy::{INVALID, MODULE, PATH};
use alfonso_core::panes::settings::review::Waiting;
use alfonso_core::panes::settings::rows::source::Mark;
use rune::accesskit::{Action, ActionData};
use serde_json::{Value, json};

use super::edits::{action_at, focus, type_over, value, wait_for};
use super::plan_recorder::{Bench, Setup, everywhere_reply, module_watch, row};
use super::*;
use crate::panes::settings::autonomy::{changed, key as level_key};
use crate::ui::level::{self, Edit, STOP_WORDS};

const OTHER: &str = "/other";
const TITLE: &str = "If you don\u{2019}t answer";

/// The two settings as a service serves them: written here, not copied
/// from any recording. `level` is the number's own schema.
fn schema(level: Value) -> Value {
    let layers = json!(["user", "workspace", "project"]);
    json!({"type": "object", "properties": {
        "autonomy": {
            "type": "object", "title": "Questions",
            "x-ck-level": "simple", "x-ck-order": 10, "x-ck-layers": layers,
            "properties": {"level": level}
        },
        "other": {
            "type": "integer", "title": "Another setting", "default": 3,
            "x-ck-level": "simple", "x-ck-order": 20, "x-ck-layers": layers
        }
    }})
}

fn served() -> Value {
    json!({
        "type": "number", "minimum": 0, "maximum": 1, "default": 0, "title": TITLE,
        "description": "At 0, the Fonso always waits. Higher values let it use the default sooner for decisions that are easy to undo. Actions marked as potentially damaging always wait for your answer.",
        "x-ck-level": "simple", "x-ck-order": 10,
        "x-ck-layers": ["user", "workspace", "project"]
    })
}

/// The settings with the number at `level`, from the layer `source`, or
/// the module's default for none, as a read names each value's source.
fn settings(level: Value, source: Option<&str>) -> (Value, Value) {
    let sources = json!({PATH: source.unwrap_or("default"), OTHER: "default"});
    (json!({"autonomy": {"level": level}, "other": 3}), sources)
}

/// The page of the module at `scope`, read as `shown` over `above`, in a
/// window whose gate has settled.
fn bench_with(scope: Level, level: Value, shown: (Value, Value), above: (Value, Value)) -> Bench {
    let mut bench = Bench::new(Setup {
        key: DraftKey::new(MODULE, scope),
        schema: schema(level),
        watch: module_watch(MODULE, 0, false),
        generation: 0,
        shown,
        above,
    });
    wait_for(&mut bench.rt, |rt| rect_of(rt, &value(rt, PATH)).is_some());
    bench
}

fn open_at(scope: Level, shown: (Value, Value)) -> Bench {
    bench_with(scope, served(), shown, settings(json!(0), None))
}

fn scopes() -> [Level; 3] {
    [
        Level::User,
        Level::Workspace("W".into()),
        Level::Project("A".into()),
    ]
}

fn slider(rt: &Runtime<App>) -> String {
    level::slider_key(&level_key(pane_id(&rt.state), PATH))
}

/// The words the number's box shows.
fn box_text(rt: &Runtime<App>) -> Option<String> {
    let key = value(rt, PATH);
    rt.elements()
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
        .and_then(|e| e.text.clone())
}

/// What a screen reader says the slider is at.
fn spoken(rt: &Runtime<App>) -> Option<String> {
    let key = slider(rt);
    rt.accessibility_tree()
        .nodes
        .iter()
        .find(|(_, node)| node.author_id() == Some(key.as_str()))
        .and_then(|(_, node)| node.value().map(str::to_owned))
}

/// Where the knob's centre stands at `at`: the knob is 18 points across.
fn on_slider(rt: &Runtime<App>, at: f32) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, &slider(rt)).expect("the slider is drawn");
    (x + 9. + at * (w - 18.), y + h / 2.)
}

/// A pointer picks the stop at `at`: pressed on the track there, nudged
/// and let go.
fn pick(rt: &mut Runtime<App>, at: usize) {
    let (x, y) = on_slider(rt, STOPS[at].get() as f32);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 1., y);
    rt.pointer_move(x, y);
    rt.pointer_up(x, y);
    settle(rt, 3);
}

/// The arrow beside the number's box.
fn arrow(rt: &Runtime<App>) -> String {
    format!("settings-reset-{}-{PATH}", pane_id(&rt.state))
}

/// The source mark `mark` beside the number's box.
fn mark(rt: &Runtime<App>, mark: Mark) -> String {
    fields::source_mark_key(&fields::source_key(pane_id(&rt.state), PATH), mark)
}

fn draft(bench: &Bench) -> Option<&alfonso_core::panes::settings::editing::Draft> {
    bench.rt.state.data.settings.drafts.get(&bench.key)
}

/// Whether the draft holds anything at all: an edit, typing or an issue.
fn untouched(bench: &Bench) -> bool {
    draft(bench).is_none()
}

/// The one edit a plan for `scope`'s draft carries, setting the number to
/// `set`.
fn edit_at(scope: &Level, set: Value) -> Value {
    let mut edit = json!({"module_id": MODULE, "layer": scope.layer(), "path": PATH, "set": set});
    match scope {
        Level::User => {}
        Level::Workspace(id) => edit["workspace_id"] = json!(id),
        Level::Project(id) => edit["project_id"] = json!(id),
    }
    edit
}

fn sent_plans(bench: &Bench) -> usize {
    bench
        .sent()
        .iter()
        .filter(|call| matches!(call, Request::LevelPlan { .. } | Request::LevelApply { .. }))
        .count()
}

fn available(bench: &Bench) -> Result<(), Waiting> {
    let s = &bench.rt.state;
    Driver::level_review(&s.data).available(
        &s.data.settings,
        Driver::level_reads(&s.data),
        &bench.key,
        Driver::owner(s, crate::state::FIRST),
    )
}

/// Each scope opens on the number as read, its box and slider agreeing and
/// every stop named, and opening stages and sends nothing.
#[test]
fn each_scope_opens_on_the_number_read_and_changes_nothing() {
    for (scope, shown, words) in [
        (Level::User, settings(json!(0), None), "0"),
        (Level::User, settings(json!(0.372), Some("user")), "0.372"),
        (
            Level::Workspace("W".into()),
            settings(json!(0.5), Some("workspace")),
            "0.5",
        ),
        (
            Level::Project("A".into()),
            settings(json!(0.4), Some("user")),
            "0.4",
        ),
    ] {
        let bench = open_at(scope.clone(), shown);
        let rt = &bench.rt;
        assert_eq!(box_text(rt).as_deref(), Some(words), "{scope:?}");
        assert_eq!(spoken(rt).as_deref(), Some(words), "{scope:?}");
        assert!(has(rt, TITLE));
        for words in STOP_WORDS {
            assert!(has(rt, words), "{words}");
        }
        assert!(untouched(&bench), "{scope:?}");
        assert_eq!(sent_plans(&bench), 0);
    }
}

/// A service that serves the setting in another shape keeps the ordinary
/// number box, with no slider and no stops.
#[test]
fn another_shape_of_the_setting_keeps_the_ordinary_box() {
    let mut older = served();
    older["maximum"] = json!(100);
    let bench = bench_with(
        Level::User,
        older,
        settings(json!(0), None),
        settings(json!(0), None),
    );
    assert!(rect_of(&bench.rt, &slider(&bench.rt)).is_none());
    assert!(!has(&bench.rt, STOP_WORDS[1]));
}

/// At every scope, typing and the slider stage exactly the number shown in
/// the box, which a review asks a plan for and nothing else.
#[test]
fn the_box_and_the_slider_stage_the_exact_number_at_every_scope() {
    for scope in scopes() {
        let mut bench = open_at(scope.clone(), settings(json!(0), None));
        let field = value(&bench.rt, PATH);
        type_over(&mut bench.rt, &field, "0.372");
        assert_eq!(
            action_at(&bench.rt, PATH),
            Some(EditAction::Set(json!(0.372)))
        );
        assert_eq!(
            spoken(&bench.rt).as_deref(),
            Some("0.372"),
            "the slider follows"
        );
        // A stop replaces typing on its way to a number.
        type_over(&mut bench.rt, &field, "0.");
        assert_eq!(box_text(&bench.rt).as_deref(), Some("0."));
        pick(&mut bench.rt, 2);
        assert_eq!(box_text(&bench.rt).as_deref(), Some("0.9"));
        assert_eq!(
            action_at(&bench.rt, PATH),
            Some(EditAction::Set(json!(0.9)))
        );
        // Arrow keys go from the exact number typed a twentieth that way, and
        // a page key to the next stop.
        type_over(&mut bench.rt, &field, "0.372");
        let key = slider(&bench.rt);
        focus(&mut bench.rt, &key);
        push(&mut bench.rt, Key::Right);
        assert_eq!(box_text(&bench.rt).as_deref(), Some("0.4"));
        push(&mut bench.rt, Key::Left);
        assert_eq!(box_text(&bench.rt).as_deref(), Some("0.35"));
        push(&mut bench.rt, Key::End);
        assert_eq!(box_text(&bench.rt).as_deref(), Some("1"));
        push(&mut bench.rt, Key::Left);
        assert_eq!(spoken(&bench.rt).as_deref(), Some("0.95"));
        push(&mut bench.rt, Key::PageDown);
        assert_eq!(spoken(&bench.rt).as_deref(), Some("0.9"));
        type_over(&mut bench.rt, &field, "0.372");
        let planned = bench.review();
        assert_eq!(
            planned.edits,
            json!([edit_at(&scope, json!(0.372))]),
            "{scope:?}: only the number, exactly as typed"
        );
        assert_eq!(bench.applies().len(), 0);
    }
}

/// Text that is no number from 0 to 1 says so under the row and stages
/// nothing; an emptied box says nothing, yet holds back review while
/// another setting's change stays staged, until a number or a stop is
/// chosen.
#[test]
fn an_emptied_box_holds_back_review_with_no_row_error_and_keeps_other_changes() {
    let mut bench = open_at(Level::User, settings(json!(0.372), Some("user")));
    let field = value(&bench.rt, PATH);
    let other = value(&bench.rt, OTHER);
    type_over(&mut bench.rt, &other, "5");
    type_over(&mut bench.rt, &field, "1.5");
    assert!(has(&bench.rt, INVALID));
    assert_eq!(action_at(&bench.rt, PATH), None);
    type_over(&mut bench.rt, &field, "0.6");
    assert!(!has(&bench.rt, INVALID));
    assert!(available(&bench).is_ok());

    // Select everything in the box and delete it.
    type_over(&mut bench.rt, &field, "9");
    push(&mut bench.rt, Key::Backspace);
    assert_eq!(box_text(&bench.rt).as_deref(), Some(""));
    assert!(!has(&bench.rt, INVALID), "an emptied box shows no error");
    assert_eq!(action_at(&bench.rt, PATH), None);
    assert_eq!(action_at(&bench.rt, OTHER), Some(EditAction::Set(json!(5))));
    assert_eq!(available(&bench), Err(Waiting::Invalid(1)));
    assert!(has(&bench.rt, &words::fix_count(1)));
    // Review… by keyboard asks for no plan.
    let review = super::super::review::REVIEW;
    bench.rt.update(|_, tx| tx.focus(review.to_owned(), true));
    push(&mut bench.rt, Key::Enter);
    assert_eq!(sent_plans(&bench), 0);

    pick(&mut bench.rt, 1);
    assert_eq!(available(&bench), Ok(()));
    let planned = bench.review();
    assert_eq!(
        planned.edits,
        json!([
            {"module_id": MODULE, "layer": "user", "path": OTHER, "set": 5},
            edit_at(&Level::User, json!(0.4))
        ])
    );
}

/// The arrow beside a number saved at the scope takes it out, never saving
/// 0; a number the scope follows from above, or the default, has no arrow
/// and keeps its source mark.
#[test]
fn a_saved_number_is_taken_out_and_a_followed_one_has_no_arrow() {
    let project = Level::Project("A".into());
    let mut bench = bench_with(
        project.clone(),
        served(),
        settings(json!(0.372), Some("project")),
        settings(json!(0.4), Some("user")),
    );
    wait_for(&mut bench.rt, |rt| rect_of(rt, &arrow(rt)).is_some());
    assert!(rect_of(&bench.rt, &mark(&bench.rt, Mark::Dot)).is_some());
    let pressed = arrow(&bench.rt);
    super::edits::enter(&mut bench.rt, &pressed);
    assert_eq!(action_at(&bench.rt, PATH), Some(EditAction::Remove));
    let planned = bench.review();
    assert_eq!(
        planned.edits,
        json!([{"module_id": MODULE, "layer": "project", "project_id": "A", "path": PATH, "remove": true}])
    );

    let inherited = open_at(project, settings(json!(0.4), Some("user")));
    assert!(rect_of(&inherited.rt, &arrow(&inherited.rt)).is_none());
    assert!(rect_of(&inherited.rt, &mark(&inherited.rt, Mark::Everywhere)).is_some());
    let fresh = open_at(Level::User, settings(json!(0), None));
    assert!(rect_of(&fresh.rt, &arrow(&fresh.rt)).is_none());
}

/// The keyboard alone reaches the box and then the slider, and a screen
/// reader's increment and decrement move it as an arrow key does, and its set
/// value to that very number.
#[test]
fn the_keyboard_and_a_screen_reader_reach_and_move_the_slider() {
    let mut bench = open_at(Level::User, settings(json!(0.372), Some("user")));
    let (field, key) = (value(&bench.rt, PATH), slider(&bench.rt));
    tab_to(&mut bench.rt, &field);
    tab_to(&mut bench.rt, &key);
    assert!(untouched(&bench), "moving focus changes nothing");
    assert!(bench.rt.accessibility_action(&key, Action::Increment, None));
    settle(&mut bench.rt, 3);
    assert_eq!(box_text(&bench.rt).as_deref(), Some("0.4"));
    assert!(bench.rt.accessibility_action(&key, Action::Increment, None));
    settle(&mut bench.rt, 3);
    assert_eq!(box_text(&bench.rt).as_deref(), Some("0.45"));
    assert!(bench.rt.accessibility_action(&key, Action::Decrement, None));
    settle(&mut bench.rt, 3);
    assert_eq!(box_text(&bench.rt).as_deref(), Some("0.4"));
    assert!(bench.rt.accessibility_action(
        &key,
        Action::SetValue,
        Some(ActionData::NumericValue(0.97))
    ));
    settle(&mut bench.rt, 3);
    assert_eq!(spoken(&bench.rt).as_deref(), Some("0.97"));
    assert_eq!(
        action_at(&bench.rt, PATH),
        Some(EditAction::Set(json!(0.97)))
    );
    assert_eq!(sent_plans(&bench), 0);
}

/// A pointer moves the knob freely and lands on a stop it is near. The box
/// shows where it holds the knob, and nothing is staged before it lets go;
/// Escape goes back to exactly what the box held, typing on its way to a number
/// included.
#[test]
fn a_pointer_moves_freely_and_stages_only_when_it_lets_go() {
    let mut bench = open_at(Level::User, settings(json!(0.372), Some("user")));
    let field = value(&bench.rt, PATH);
    type_over(&mut bench.rt, &field, "0.");
    let (x, y) = on_slider(&bench.rt, 0.8);
    bench.rt.pointer_move(x, y);
    bench.rt.pointer_down(x, y);
    settle(&mut bench.rt, 2);
    assert_eq!(box_text(&bench.rt).as_deref(), Some("0.8"));
    assert_eq!(spoken(&bench.rt).as_deref(), Some("0.8"));
    for (held, shown) in [
        (0.55, "0.55"),
        (0.415, "0.4"),
        (0.385, "0.4"),
        (0.36, "0.36"),
    ] {
        let (x, y) = on_slider(&bench.rt, held);
        bench.rt.pointer_move(x, y);
        settle(&mut bench.rt, 2);
        assert_eq!(
            box_text(&bench.rt).as_deref(),
            Some(shown),
            "held at {held}"
        );
    }
    assert_eq!(action_at(&bench.rt, PATH), Some(EditAction::Set(json!(0))));
    bench.rt.key(KeyEvent::from(Key::Escape));
    settle(&mut bench.rt, 2);
    bench.rt.pointer_up(x, y);
    settle(&mut bench.rt, 3);
    // The box was left, so it says what it stands for.
    assert_eq!(box_text(&bench.rt).as_deref(), Some("0"));
    assert_eq!(action_at(&bench.rt, PATH), Some(EditAction::Set(json!(0))));

    pick(&mut bench.rt, 2);
    assert_eq!(
        action_at(&bench.rt, PATH),
        Some(EditAction::Set(json!(0.9)))
    );
    let (x, y) = on_slider(&bench.rt, 0.55);
    bench.rt.pointer_move(x, y);
    bench.rt.pointer_down(x, y);
    bench.rt.pointer_up(x, y);
    settle(&mut bench.rt, 3);
    assert_eq!(
        action_at(&bench.rt, PATH),
        Some(EditAction::Set(json!(0.55))),
        "between two stops"
    );
}

/// Changing back to the number saved stages nothing, and the draft goes.
#[test]
fn changing_back_to_the_saved_number_leaves_no_change() {
    let mut bench = open_at(Level::User, settings(json!(0.372), Some("user")));
    let field = value(&bench.rt, PATH);
    pick(&mut bench.rt, 1);
    assert_eq!(
        action_at(&bench.rt, PATH),
        Some(EditAction::Set(json!(0.4)))
    );
    type_over(&mut bench.rt, &field, "0.372");
    assert_eq!(action_at(&bench.rt, PATH), None);
    assert!(untouched(&bench));

    let mut fresh = open_at(Level::User, settings(json!(0), None));
    pick(&mut fresh.rt, 3);
    pick(&mut fresh.rt, 0);
    assert!(
        untouched(&fresh),
        "the default 0, chosen again, is no change"
    );
}

/// A slider press drawn before its row went out of sight, or before the
/// window moved to another scope, does nothing.
#[test]
fn a_press_from_a_row_no_longer_shown_or_another_scope_does_nothing() {
    let mut bench = open_at(Level::User, settings(json!(0.372), Some("user")));
    let key = bench.key.clone();
    let held = fields::target(&bench.rt.state, &key, PATH);
    let window = bench.rt.state.windows.first_id();
    bench
        .rt
        .update(|s, _| s.windows.first_mut().panes.settings.page = Page::Appearance);
    settle(&mut bench.rt, 3);
    let press = held.clone();
    bench.rt.update(move |s, _| {
        changed(
            s,
            window,
            &press,
            Edit::Step {
                up: true,
                far: false,
            },
        )
    });
    assert!(untouched(&bench), "a hidden row takes no step");

    bench.rt.update(|s, _| {
        let views = &mut s.windows.first_mut().panes.settings;
        views.page = Page::Module(MODULE.into());
        views.level = Level::Project("A".into());
    });
    settle(&mut bench.rt, 3);
    let press = held.clone();
    bench
        .rt
        .update(move |s, _| changed(s, window, &press, Edit::Limit(STOPS[3])));
    assert!(
        untouched(&bench),
        "Everywhere's press reaches no other scope"
    );
    assert_eq!(sent_plans(&bench), 0);
}

/// Review asks for one plan of exactly the number; Cancel keeps the draft;
/// Approve, through the gate, sends one approval and the draft goes.
#[test]
fn review_cancel_and_one_gated_approval() {
    let mut bench = open_at(Level::User, settings(json!(0), None));
    let field = value(&bench.rt, PATH);
    type_over(&mut bench.rt, &field, "0.372");
    let planned = bench.review();
    assert_eq!(planned.edits, json!([edit_at(&Level::User, json!(0.372))]));
    bench.cancel();
    assert_eq!(
        action_at(&bench.rt, PATH),
        Some(EditAction::Set(json!(0.372)))
    );
    let planned = bench.review();
    let reply = everywhere_reply(
        21,
        json!([row(
            MODULE,
            None,
            PATH,
            (json!(0), "default"),
            (json!(0.372), "user")
        )]),
    )
    .changeset(
        "/apply_plan/edit_plan/write_back/0/module_id",
        json!(MODULE),
    );
    bench.approve(&planned, &reply);
    assert_eq!(bench.applies().len(), 1);
}

/// Two windows on the same draft: a press the second window drew before
/// the draft ended does nothing in the draft begun since, and while the
/// first window reviews, the second's slider takes no input.
#[test]
fn a_second_window_s_stale_press_changes_nothing() {
    const B: &str = "b";
    let mut bench = open_at(Level::User, settings(json!(0.372), Some("user")));
    bench.rt.update(|s, _| {
        s.open_test_window(B);
        let now = crate::gate::now(s);
        *s.windows.get_mut(Some(B)).gate = alfonso_core::gate::Gate::settled(now);
        let views = &mut s.windows.get_mut(Some(B)).panes.settings;
        views.page = Page::Module(MODULE.into());
    });
    bench.rt.set_window_key(Some(B));
    settle(&mut bench.rt, 3);
    let key = bench.key.clone();
    let in_b = bench.rt.state.windows.id_of(Some(B));
    let drawn_in_b = fields::target(&bench.rt.state, &key, PATH);
    bench.rt.set_window_key(None);
    settle(&mut bench.rt, 3);

    let field = value(&bench.rt, PATH);
    type_over(&mut bench.rt, &field, "0.5");
    let discard = key.clone();
    bench
        .rt
        .update(move |s, _| assert!(Driver::discard_draft(s, crate::state::FIRST, &discard)));
    type_over(&mut bench.rt, &field, "0.6");
    let press = drawn_in_b.clone();
    bench
        .rt
        .update(move |s, _| changed(s, in_b, &press, Edit::Limit(STOPS[3])));
    assert_eq!(
        action_at(&bench.rt, PATH),
        Some(EditAction::Set(json!(0.6))),
        "B's press was drawn over the draft that was discarded"
    );

    let planned = bench.review();
    assert_eq!(planned.edits, json!([edit_at(&Level::User, json!(0.6))]));
    let fresh = fields::target(&bench.rt.state, &key, PATH);
    bench
        .rt
        .update(move |s, _| changed(s, in_b, &fresh, Edit::Limit(STOPS[0])));
    assert_eq!(
        action_at(&bench.rt, PATH),
        Some(EditAction::Set(json!(0.6))),
        "the draft under review takes nothing from the other window"
    );
}
