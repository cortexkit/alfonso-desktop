//! A setting's row and its own page as the person meets them: a value no
//! one set, one the reply left out, one left from an earlier read, and
//! Read again; a control drawn over a row, a draft, a scope or a schema
//! that has since been replaced; removing an entry of named settings; and
//! adding and moving a list's items by pointer, keyboard and screen
//! reader. Reads are answered through the settings driver's own recorder,
//! which keeps every request it would send, so each test also shows what
//! was never sent.

use alfonso_core::panes::settings::editing::{self, ListEdit};
use alfonso_core::panes::settings::levels::Read;

use super::edits::{action_at, enter, focus, level_control, type_over, wait_for};
use super::plan_recorder::{Bench, Setup, module_watch};
use super::*;
use crate::source::settings_reads::take_shows;

/// Everywhere's page of `demo`, whose reply leaves out the switch the
/// module declares a default for: AI Model Routing's paid credits, here
/// in a sample module.
fn missing_switch() -> Bench {
    Bench::new(Setup {
        key: DraftKey::new("demo", Level::User),
        schema: json!({"type": "object", "properties": {
            "paid": {"type": "boolean", "title": "Allow paid credits", "default": true},
            "limit": {"type": "integer", "title": "Limit", "default": 2}
        }}),
        watch: module_watch("demo", 0, false),
        generation: 0,
        shown: (json!({"limit": 2}), json!({"/limit": "default"})),
        above: (
            json!({"paid": true, "limit": 2}),
            json!({"/paid": "default", "/limit": "default"}),
        ),
    })
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn role_of(rt: &Runtime<App>, key: &str) -> Option<&'static str> {
    rt.elements()
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .map(|e| e.role)
}

fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.label.clone())
}

/// What the bench sent that changes something or gives a plan back: a
/// plan, an approval or a discard. A read changes nothing.
fn writes(bench: &Bench) -> Vec<&Request> {
    bench
        .sent()
        .iter()
        .filter(|call| {
            matches!(
                call,
                Request::LevelPlan { .. } | Request::LevelApply { .. } | Request::Discard(_)
            )
        })
        .collect()
}

/// The reads of `key` the bench sent since it was ready.
fn reads_of(bench: &Bench, key: &DraftKey) -> Vec<Read> {
    bench
        .sent()
        .iter()
        .filter_map(|call| match call {
            Request::Shows(read) if read.key() == key => Some(read.clone()),
            _ => None,
        })
        .collect()
}

/// Waits for the next read of `key` after the bench's last one, and marks
/// it seen.
fn next_read(bench: &mut Bench, key: &DraftKey) -> Read {
    let seen = bench.seen;
    let find = |rt: &Runtime<App>| {
        calls(rt)
            .iter()
            .enumerate()
            .skip(seen)
            .find_map(|(at, call)| match call {
                Request::Shows(read) if read.key() == key => Some((at, read.clone())),
                _ => None,
            })
    };
    wait_for(&mut bench.rt, |rt| find(rt).is_some());
    let (at, read) = find(&bench.rt).unwrap();
    bench.seen = at + 1;
    read
}

#[test]
fn settings_read_again_keeps_the_form_and_links_in_place() {
    use crate::test_support::waiting::observe;

    for (nested, retry) in [(false, false), (true, false), (false, true)] {
        let mut bench = if nested {
            Bench::new(Setup {
                key: DraftKey::new("demo", Level::User),
                schema: json!({"type":"object", "properties":{
                    "flags":{"type":"array", "items":{"type":"boolean"}}
                }}),
                watch: module_watch("demo", 0, false),
                generation: 0,
                shown: (json!({"flags":[false,"invalid"]}), json!({"/flags":"user"})),
                above: (json!({}), json!({})),
            })
        } else {
            missing_switch()
        };
        let key = bench.key.clone();
        let pane = pane_id(&bench.rt.state);
        let page_link = format!("settings-read-again-{pane}");
        let field_link = fields::read_again_key(pane, if nested { "/flags/1" } else { "/paid" });
        let field = fields::control_key(pane, if nested { "/flags/0" } else { "/limit" });
        if nested {
            bench
                .rt
                .update(|s, tx| go(s, pane, Page::Values("demo".into(), "/flags".into()), tx));
        }
        if retry {
            enter(&mut bench.rt, &field_link);
            let first = next_read(&mut bench, &key);
            bench
                .rt
                .update(|s, _| take_shows(&mut s.data, &first, None, None));
        }
        let link = if retry { &page_link } else { &field_link };
        wait_for(&mut bench.rt, |rt| {
            rect_of(rt, link).is_some() && rect_of(rt, &field).is_some()
        });
        focus(&mut bench.rt, link);
        settle(&mut bench.rt, 3);
        let start = calls(&bench.rt).len();
        let requested = |rt: &Runtime<App>| {
            calls(rt)[start..].iter().find_map(|call| match call {
                Request::Shows(read) if read.key() == &key => Some(read.clone()),
                _ => None,
            })
        };
        let seen = observe(
            &mut bench.rt,
            link,
            |rt| requested(rt).is_some(),
            |rt| {
                let at = rect_of(rt, link);
                if let Some(at) = at {
                    click(rt, at);
                    settle(rt, 2);
                }
                assert_eq!(
                    calls(rt)[start..]
                        .iter()
                        .filter(|call| matches!(call, Request::Shows(read) if read.key() == &key))
                        .count(),
                    1
                );
                let read = requested(rt).unwrap();
                rt.update(|s, _| take_shows(&mut s.data, &read, None, None));
            },
            |rt| {
                rect_of(rt, &page_link).is_some()
                    && has(rt, alfonso_core::wire::settings::lifecycle::UNREADABLE)
            },
        );
        let moved = seen.while_waiting_at(&[link, &field, &page_link]);
        assert!(
            moved.is_empty(),
            "nested={nested}, retry={retry}: {moved:?}"
        );
        assert_eq!(seen.focus_problem(), None, "nested={nested}, retry={retry}");
        assert!(writes(&bench).is_empty());
    }
}

/// A missing global switch with a default is Unknown: it has no switch,
/// says why and offers Read again for that module at that scope. Read
/// again asks for exactly one read; its answer brings back the value and
/// its source, the row's switch, and no draft, and nothing is written.
#[test]
fn read_again_restores_a_missing_value_and_its_source_with_no_draft_or_write() {
    let mut bench = missing_switch();
    let pane = pane_id(&bench.rt.state);
    let control = fields::control_key(pane, "/paid");
    let again = fields::read_again_key(pane, "/paid");
    assert!(bench.shows(words::TAG_UNKNOWN));
    assert!(bench.shows("Demo didn\u{2019}t report this value."));
    assert!(!has_key(&bench.rt, &control), "no switch, so no false Off");
    assert_eq!(role_of(&bench.rt, &again), Some("link"));
    assert_eq!(
        label_of(&bench.rt, &again).as_deref(),
        Some("Read Demo\u{2019}s settings again")
    );

    enter(&mut bench.rt, &again);
    let key = bench.key.clone();
    assert_eq!(reads_of(&bench, &key).len(), 1, "one read, of this level");
    bench.read(
        0,
        (
            json!({"paid": false, "limit": 2}),
            json!({"/paid": "user", "/limit": "default"}),
        ),
        (
            json!({"paid": true, "limit": 2}),
            json!({"/paid": "default", "/limit": "default"}),
        ),
    );
    wait_for(&mut bench.rt, |rt| role_of(rt, &control) == Some("switch"));
    // The value's source comes back: the dot of a value set here, said
    // aloud by its row.
    let dot = fields::source_mark_key(
        &fields::source_key(pane, "/paid"),
        alfonso_core::panes::settings::rows::source::Mark::Dot,
    );
    assert!(has_key(&bench.rt, &dot));
    let row = fields::row_key(pane, "/paid");
    assert_eq!(
        bench
            .rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(row.as_str()) && !e.exiting)
            .and_then(|e| e.description)
            .as_deref(),
        Some(words::SET_EVERYWHERE)
    );
    assert!(!bench.shows(words::TAG_UNKNOWN));
    assert!(!has_key(&bench.rt, &again));
    assert!(bench.rt.state.data.settings.drafts.is_empty(), "no draft");
    assert!(
        writes(&bench).is_empty(),
        "nothing written: {:?}",
        writes(&bench)
    );
    assert!(crate::gate::take_attempted().is_empty());
}

/// Read again that fails keeps the value Unknown with no control, marks
/// the values left from the earlier read Out of date, says the level
/// couldn't be read and offers to read it again: a second read then
/// brings the value back. Nothing is written either way.
#[test]
fn read_again_that_fails_keeps_unknown_marks_old_values_and_reads_again() {
    let mut bench = missing_switch();
    let pane = pane_id(&bench.rt.state);
    let key = bench.key.clone();
    let control = fields::control_key(pane, "/paid");
    enter(&mut bench.rt, &fields::read_again_key(pane, "/paid"));
    let read = next_read(&mut bench, &key);
    bench
        .rt
        .update(move |s, _| take_shows(&mut s.data, &read, None, None));
    settle(&mut bench.rt, 3);
    assert!(bench.shows(words::TAG_UNKNOWN), "still no value to use");
    assert!(!has_key(&bench.rt, &control), "and no switch");
    assert!(
        bench.shows(words::TAG_STALE),
        "the limit is from the earlier read"
    );
    assert!(bench.shows(alfonso_core::wire::settings::lifecycle::UNREADABLE));
    let page_again = format!("settings-read-again-{pane}");
    assert!(has_key(&bench.rt, &page_again));
    assert!(bench.rt.state.data.settings.drafts.is_empty());
    assert!(writes(&bench).is_empty());

    enter(&mut bench.rt, &page_again);
    bench.read(
        0,
        (
            json!({"paid": true, "limit": 2}),
            json!({"/paid": "default", "/limit": "default"}),
        ),
        (
            json!({"paid": true, "limit": 2}),
            json!({"/paid": "default", "/limit": "default"}),
        ),
    );
    wait_for(&mut bench.rt, |rt| role_of(rt, &control) == Some("switch"));
    assert!(!bench.shows(words::TAG_STALE) && !bench.shows(words::TAG_UNKNOWN));
    assert!(bench.rt.state.data.settings.drafts.is_empty());
    assert!(writes(&bench).is_empty());
}

/// The two replies can straddle a save even when the person has made no
/// edits here. No conflict footer is present to offer the next read.
#[test]
fn a_split_read_without_a_draft_still_offers_read_again() {
    let mut bench = missing_switch();
    let pane = pane_id(&bench.rt.state);
    let key = bench.key.clone();
    let pair = bench.rt.state.data.settings.show_pairs[&key].clone();
    let mut shown = pair.shown.clone();
    shown.base_generation += 1;
    enter(&mut bench.rt, &fields::read_again_key(pane, "/paid"));
    let read = next_read(&mut bench, &key);
    bench
        .rt
        .update(|s, _| take_shows(&mut s.data, &read, Some(shown), Some(pair.above.clone())));
    settle(&mut bench.rt, 3);
    assert_eq!(
        Driver::level_reads(&bench.rt.state.data).status(&key),
        rules::levels::Status::GenerationMismatch
    );
    let retry = format!("settings-read-again-{pane}");
    assert_eq!(
        role_of(&bench.rt, &retry),
        Some("link"),
        "no retry for the unfinished pair"
    );
    enter(&mut bench.rt, &retry);
    assert_eq!(reads_of(&bench, &key).len(), 2);
    let data = (
        json!({"paid":true, "limit":2}),
        json!({"/paid":"default", "/limit":"default"}),
    );
    bench.read(1, data.clone(), data);
    assert!(!has_key(&bench.rt, &retry));
    assert_eq!(
        role_of(&bench.rt, &fields::control_key(pane, "/paid")),
        Some("switch")
    );
    assert!(bench.rt.state.data.settings.drafts.is_empty());
    assert!(writes(&bench).is_empty());
}

/// An answer to Read again that comes after the window moved to a project
/// lands on the scope it was asked for alone: the project's page keeps
/// reading its own settings, nothing widens to Everywhere's, no draft is
/// made and nothing is written. Back at Everywhere the value is there.
#[test]
fn a_late_read_again_answer_lands_on_its_own_scope_after_the_window_moves() {
    let mut bench = missing_switch();
    let pane = pane_id(&bench.rt.state);
    let everywhere = bench.key.clone();
    let project = DraftKey::new("demo", Level::Project("A".into()));
    enter(&mut bench.rt, &fields::read_again_key(pane, "/paid"));
    let late = next_read(&mut bench, &everywhere);
    bench.rt.update(|s, _| {
        s.windows.first_mut().panes.settings.level = Level::Project("A".into());
    });
    settle(&mut bench.rt, 3);
    let answer = alfonso_core::wire::settings::decode_show(
        &serde_json::to_vec(&json!({
            "module_id": "demo", "base_generation": 0, "stamped": false,
            "effective": {"paid": false, "limit": 2},
            "sources": {"/paid": "user", "/limit": "default"},
            "layers": [{"layer": "user", "document": {"paid": false}}]
        }))
        .unwrap(),
    )
    .unwrap();
    let mut above = answer.clone();
    above.through = Some("fleet".into());
    bench
        .rt
        .update(move |s, _| take_shows(&mut s.data, &late, Some(answer), Some(above)));
    settle(&mut bench.rt, 3);
    let data = &bench.rt.state.data;
    let reads = Driver::level_reads(data);
    assert_eq!(
        reads
            .shown(&data.settings, &everywhere)
            .and_then(|show| show.value_at("/paid")),
        Some(&json!(false)),
        "the answer is Everywhere's"
    );
    assert!(
        reads.shown(&data.settings, &project).is_none(),
        "the project shows nothing of it"
    );
    assert!(bench.shows(rules::MODULE_READING));
    assert!(!has_key(&bench.rt, &fields::control_key(pane, "/paid")));
    assert!(data.settings.drafts.is_empty());
    assert!(writes(&bench).is_empty());

    bench.rt.update(|s, _| {
        s.windows.first_mut().panes.settings.level = Level::User;
    });
    settle(&mut bench.rt, 3);
    let control = fields::control_key(pane, "/paid");
    wait_for(&mut bench.rt, |rt| role_of(rt, &control) == Some("switch"));
    assert!(writes(&bench).is_empty());
}

#[test]
fn settings_read_again_stays_on_its_page_when_appearance_is_opened() {
    let mut bench = missing_switch();
    let pane = pane_id(&bench.rt.state);
    let field = fields::control_key(pane, "/paid");
    let link = fields::read_again_key(pane, "/paid");
    enter(&mut bench.rt, &link);
    let key = bench.key.clone();
    let read = next_read(&mut bench, &key);
    let appearance = nav_key(pane, &Page::Appearance);
    let target = rect_of(&bench.rt, &appearance).expect("Appearance is in the page list");
    click(&mut bench.rt, target);
    let theme = appearance::control_key(&bench.rt.state, pane, rules::search::Control::Theme);
    wait_for(&mut bench.rt, |rt| rect_of(rt, &theme).is_some());
    settle(&mut bench.rt, 3);
    let before = rect_of(&bench.rt, &theme).unwrap();
    for _ in 0..66 {
        bench.rt.frame(1. / 60.);
        assert_eq!(rect_of(&bench.rt, &theme), Some(before));
        assert!(!has_key(&bench.rt, &link) && !has_key(&bench.rt, &field));
    }
    bench
        .rt
        .update(|s, _| take_shows(&mut s.data, &read, None, None));
    settle(&mut bench.rt, 3);
    assert_eq!(rect_of(&bench.rt, &theme), Some(before));
    assert!(!bench.shows(alfonso_core::wire::settings::lifecycle::UNREADABLE));
    let back = nav_key(pane, &Page::Module(key.module_id));
    let target = rect_of(&bench.rt, &back).expect("the module is in the page list");
    click(&mut bench.rt, target);
    wait_for(&mut bench.rt, |rt| has_key(rt, &link));
    assert!(bench.shows(alfonso_core::wire::settings::lifecycle::UNREADABLE));
}

#[test]
fn optional_panel_default_starts_unset_and_stages_only_the_entered_value() {
    let mut bench = Bench::new(Setup {
        key: DraftKey::new("demo", Level::User),
        schema: json!({"type":"object", "properties": {
            "panels":{"type":"object", "default":{}, "properties":{
                "audit":{"type":"object", "properties":{
                    "extra":{"type":"integer", "title":"Additional models", "default":0}
                }}
            }}
        }}),
        watch: module_watch("demo", 0, false),
        generation: 0,
        shown: (json!({"panels":{}}), json!({"/panels":"default"})),
        above: (json!({"panels":{}}), json!({"/panels":"default"})),
    });
    let pane = pane_id(&bench.rt.state);
    let path = "/panels/audit/extra";
    assert!(bench.shows("Additional models"));
    assert!(!bench.shows(words::TAG_UNKNOWN));
    assert!(!has_key(&bench.rt, &fields::read_again_key(pane, path)));
    assert!(bench.rt.state.data.settings.drafts.is_empty());
    let control = fields::control_key(pane, path);
    assert!(has_key(&bench.rt, &control));
    type_over(&mut bench.rt, &control, "2");
    assert_eq!(action_at(&bench.rt, path), Some(EditAction::Set(json!(2))));
    assert_eq!(
        bench.rt.state.data.settings.drafts[&bench.key].held().len(),
        1
    );
    assert!(writes(&bench).is_empty());
    assert!(crate::gate::take_attempted().is_empty());
}

/// A switch no one has set and that has no default reads Not set, never
/// Off: its control is a menu of On and Off, neither picked, and Off is
/// a change the person makes.
#[test]
fn an_unset_switch_reads_not_set_and_off_is_picked_not_assumed() {
    let mut bench = Bench::new(Setup {
        key: DraftKey::new("demo", Level::User),
        schema: json!({"type": "object", "properties": {
            "flag": {"type": "boolean", "title": "Flag"}
        }}),
        watch: module_watch("demo", 0, false),
        generation: 0,
        shown: (json!({}), json!({})),
        above: (json!({}), json!({})),
    });
    let pane = pane_id(&bench.rt.state);
    let control = fields::control_key(pane, "/flag");
    assert_eq!(role_of(&bench.rt, &control), Some("button"));
    assert!(bench.shows(rules::NOT_SET));
    enter(&mut bench.rt, &control);
    wait_for(&mut bench.rt, |rt| rt.state.windows.first().menu.is_some());
    push(&mut bench.rt, Key::Down);
    push(&mut bench.rt, Key::Enter);
    assert_eq!(
        action_at(&bench.rt, "/flag"),
        Some(EditAction::Set(json!(false)))
    );
    wait_for(&mut bench.rt, |rt| role_of(rt, &control) == Some("switch"));
    assert!(bench.shows(words::TAG_EDITED));
}

/// A page of the sample reader holding `properties`, with `user` saved in
/// Everywhere's own file and every value's source that layer.
fn form(properties: Value, user: Value, page: Page) -> Runtime<App> {
    let mut rt = window_of((1440., 800.));
    rt.update(move |s, _| {
        sample::setup(s, page);
        let schema = alfonso_core::wire::settings::decode_schema(
            json!({"module_id": sample::READER, "schema_digest": "test",
                "schema": {"properties": properties}})
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        let sources = sample::sources(&schema, &user, |_| "user".into());
        let show = serde_json::from_value(json!({
            "module_id": sample::READER, "base_generation": 1, "stamped": true,
            "effective": user, "sources": sources,
            "layers": [{"layer": "user", "document": user}]
        }))
        .unwrap();
        sample::install(s, (schema, show));
    });
    wait_for(&mut rt, |rt| rect_of(rt, &level_control(rt)).is_some());
    rt
}

fn names(values: Value) -> Runtime<App> {
    form(
        json!({"names": {"type": "array", "x-ck-ordered": true, "items": {"type": "string"}}}),
        json!({"names": values}),
        Page::Values(sample::READER.into(), "/names".into()),
    )
}

fn reader() -> DraftKey {
    DraftKey::new(sample::READER, Level::User)
}

/// A press made with what a control was drawn with, as one left over from
/// a menu, a chooser or an earlier frame acts.
fn press_drawn(
    rt: &mut Runtime<App>,
    drawn: &editing::Target,
    edit: impl FnOnce(&mut editing::DraftForms<'_>) -> bool + 'static,
) -> Option<bool> {
    let drawn = drawn.clone();
    let out = std::rc::Rc::new(std::cell::Cell::new(None));
    let into = out.clone();
    rt.update(move |s, tx| into.set(act(s, tx.window_key(), &drawn, edit)));
    settle(rt, 2);
    out.get()
}

/// A control does nothing once its row, its draft, its scope or its schema
/// has been replaced: an item's press after the list moved, a press over
/// a draft since discarded, one from Everywhere after the window moved to
/// a project, and one drawn with an earlier schema. A control drawn now
/// acts.
#[test]
fn a_control_does_nothing_once_its_row_draft_scope_or_schema_is_replaced() {
    let mut rt = names(json!(["one", "two"]));
    let key = reader();
    let first = fields::target(&rt.state, &key, "/names/0").item(Some(json!("one")));
    let control = edits_value(&rt, "/names/0");
    focus(&mut rt, &control);
    press(
        &mut rt,
        Key::Down,
        Mods {
            alt: true,
            ..Mods::default()
        },
    );
    assert_eq!(
        action_at(&rt, "/names"),
        Some(EditAction::Set(json!(["two", "one"])))
    );
    // The row moved: its place holds another item now.
    assert_eq!(
        press_drawn(&mut rt, &first, |draft| draft
            .list_edit("/names", ListEdit::Remove(0))),
        None
    );
    assert_eq!(
        action_at(&rt, "/names"),
        Some(EditAction::Set(json!(["two", "one"])))
    );
    let now = fields::target(&rt.state, &key, "/names/0").item(Some(json!("two")));
    assert_eq!(
        press_drawn(&mut rt, &now, |draft| draft
            .list_edit("/names", ListEdit::Remove(0))),
        Some(true)
    );
    assert_eq!(
        action_at(&rt, "/names"),
        Some(EditAction::Set(json!(["one"])))
    );

    // The draft is discarded: a control drawn over it adds to no new one.
    let over_draft = fields::target(&rt.state, &key, "/names");
    rt.update(|s, tx| {
        assert!(Driver::discard_draft(s, tx.window_key(), &reader()));
    });
    settle(&mut rt, 2);
    assert_eq!(
        press_drawn(&mut rt, &over_draft, |draft| draft
            .list_edit("/names", ListEdit::Append(json!("three")))),
        None
    );
    assert!(!rt.state.data.settings.drafts.contains_key(&key));

    // The window moved to a project: Everywhere's control acts on nothing.
    let everywhere = fields::target(&rt.state, &key, "/names");
    rt.update(|s, _| {
        s.windows.first_mut().panes.settings.level = Level::Project("P".into());
    });
    settle(&mut rt, 2);
    assert_eq!(
        press_drawn(&mut rt, &everywhere, |draft| draft
            .list_edit("/names", ListEdit::Append(json!("three")))),
        None
    );
    assert!(rt.state.data.settings.drafts.is_empty());
    rt.update(|s, _| {
        s.windows.first_mut().panes.settings.level = Level::User;
    });
    settle(&mut rt, 2);

    // A new schema replaces every control drawn with the old one.
    let old_schema = fields::target(&rt.state, &key, "/names");
    rt.update(|s, _| {
        let Some(Ok(schema)) = s.data.settings.schemas.get(sample::READER).cloned() else {
            panic!("the reader's schema");
        };
        let mut newer = schema;
        newer.schema_digest = "newer".into();
        take_schema(&mut s.data, sample::READER.into(), Ok(newer));
    });
    settle(&mut rt, 2);
    assert_eq!(
        press_drawn(&mut rt, &old_schema, |draft| draft
            .list_edit("/names", ListEdit::Append(json!("three")))),
        None
    );
    assert!(rt.state.data.settings.drafts.is_empty());
    let fresh = fields::target(&rt.state, &key, "/names");
    assert_eq!(
        press_drawn(&mut rt, &fresh, |draft| draft
            .list_edit("/names", ListEdit::Append(json!("three")))),
        Some(true)
    );
}

fn edits_value(rt: &Runtime<App>, path: &str) -> String {
    super::edits::value(rt, path)
}

/// A change of depth doesn't leave the page, change the scope or replace
/// the schema. It can still retire the control whose event is queued.
#[test]
fn a_press_on_an_expert_field_does_nothing_after_simple_hides_it() {
    let mut rt = form(
        json!({
            "plain": {"type":"boolean", "x-ck-level":"simple"},
            "special": {"type":"boolean", "x-ck-level":"expert"}
        }),
        json!({"plain":true, "special":false}),
        Page::Module(sample::READER.into()),
    );
    let pane = pane_id(&rt.state);
    let special = fields::control_key(pane, "/special");
    let plain = fields::control_key(pane, "/plain");
    enter(&mut rt, &toolbar::depth_key(pane, Depth::Expert));
    wait_for(&mut rt, |rt| role_of(rt, &special) == Some("switch"));
    let queued = fields::target(&rt.state, &reader(), "/special");
    enter(&mut rt, &toolbar::depth_key(pane, Depth::Simple));
    wait_for(&mut rt, |rt| !has_key(rt, &special));
    assert_eq!(role_of(&rt, &plain), Some("switch"));
    assert_eq!(
        press_drawn(&mut rt, &queued, |draft| draft
            .stage("/special", EditAction::Set(json!(true)))),
        None
    );
    assert!(rt.state.data.settings.drafts.is_empty());
    enter(&mut rt, &plain);
    assert_eq!(
        action_at(&rt, "/plain"),
        Some(EditAction::Set(json!(false)))
    );
    assert_eq!(action_at(&rt, "/special"), None);
}

#[test]
fn leaving_settings_retires_a_queued_list_press() {
    let mut rt = names(json!(["one", "two"]));
    let key = reader();
    let first = fields::target(&rt.state, &key, "/names/0").item(Some(json!("one")));
    assert!(shows_draft(&rt.state, crate::state::FIRST, &key));
    rt.update(|s, _| s.show_view_keyed("Analytics"));
    assert!(!shows_draft(&rt.state, crate::state::FIRST, &key));
    assert_eq!(
        press_drawn(&mut rt, &first, |draft| draft
            .list_edit("/names", ListEdit::Remove(0))),
        None
    );
    assert!(rt.state.data.settings.drafts.is_empty());
}

#[test]
fn a_missing_table_cell_is_not_the_switch_template_default() {
    let rt = form(
        json!({
            "limits": {"type":"object", "title":"Output limit", "x-ck-key-kind":"model_ref",
                "x-ck-table":"per_model", "patternProperties":{"^.+$":{"type":"integer", "default":4096}}},
            "streaming": {"type":"object", "title":"Streaming", "x-ck-key-kind":"model_ref",
                "x-ck-table":"per_model", "patternProperties":{"^.+$":{"type":"boolean", "default":true}}}
        }),
        json!({"limits":{"a":10,"b":20,"c":30}, "streaming":{"a":false,"c":"unknown"}}),
        Page::Values(sample::READER.into(), "/limits".into()),
    );
    let role = |name| {
        role_of(
            &rt,
            &fields::control_key(pane_id(&rt.state), &format!("/streaming/{name}")),
        )
    };
    assert_eq!(role("a"), Some("switch"));
    assert_eq!(
        role("b"),
        Some("button"),
        "an unset cell should offer On and Off, not invent one"
    );
    assert_ne!(role("c"), Some("switch"));
    assert!(has(&rt, words::TAG_UNREADABLE));
}

#[test]
fn a_switch_list_never_presents_a_malformed_item_as_off() {
    let rt = form(
        json!({"flags": {"type": "array", "items": {"type": "boolean"}}}),
        json!({"flags": [false, "unknown"]}),
        Page::Values(sample::READER.into(), "/flags".into()),
    );
    let bad = fields::control_key(pane_id(&rt.state), "/flags/1");
    assert_ne!(role_of(&rt, &bad), Some("switch"));
    assert!(has(&rt, words::TAG_UNREADABLE));
}

/// The calls the settings driver would have sent that make a plan, send an
/// approval or give a plan back.
fn plans(rt: &Runtime<App>) -> Vec<&Request> {
    calls(rt)
        .iter()
        .filter(|call| {
            matches!(
                call,
                Request::LevelPlan { .. } | Request::LevelApply { .. } | Request::Discard(_)
            )
        })
        .collect()
}

/// A press queued before the window left Settings acted on nothing and
/// left nothing: no draft, and no plan asked for. Back in Settings, on the
/// list's own page again, the same item's control acts as drawn, and only
/// the person's Review would ask for a plan.
#[test]
fn a_list_press_acts_again_once_the_window_is_back_in_settings() {
    let mut rt = names(json!(["one", "two"]));
    rt.update(|s, _| s.settings_reads.calls = Some(Vec::new()));
    let key = reader();
    let first = fields::target(&rt.state, &key, "/names/0").item(Some(json!("one")));
    rt.update(|s, _| s.show_view_keyed("Analytics"));
    settle(&mut rt, 2);
    assert_eq!(
        press_drawn(&mut rt, &first, |draft| draft
            .list_edit("/names", ListEdit::Remove(0))),
        None
    );
    assert!(rt.state.data.settings.drafts.is_empty(), "no stale draft");
    assert!(plans(&rt).is_empty(), "no plan");

    rt.update(|s, _| s.show_view_keyed(crate::views::SETTINGS_PLACE));
    settle(&mut rt, 3);
    assert!(shows_draft(&rt.state, crate::state::FIRST, &key));
    assert_eq!(
        rt.state.windows.first().panes.settings.page,
        Page::Values(sample::READER.into(), "/names".into())
    );
    let again = fields::target(&rt.state, &key, "/names/0").item(Some(json!("one")));
    assert_eq!(
        press_drawn(&mut rt, &again, |draft| draft
            .list_edit("/names", ListEdit::Remove(0))),
        Some(true)
    );
    assert_eq!(
        action_at(&rt, "/names"),
        Some(EditAction::Set(json!(["two"])))
    );
    assert_eq!(
        rt.state.data.settings.drafts.len(),
        1,
        "one draft, this one"
    );
    assert!(plans(&rt).is_empty(), "an edit asks for no plan");
}

/// A press from a setting's own page acts on nothing once the window has
/// gone back to the module's page, where that item isn't drawn, while the
/// setting's own row there still takes its press. A press on a setting
/// inside an entry acts only while that entry is open.
#[test]
fn a_press_from_a_page_or_entry_the_window_has_left_acts_on_nothing() {
    // Beside another setting, since a module's only list opens in place of
    // its page.
    let mut rt = form(
        json!({
            "names": {"type": "array", "x-ck-ordered": true, "items": {"type": "string"}},
            "limit": {"type": "integer"},
        }),
        json!({"names": ["one", "two"]}),
        Page::Values(sample::READER.into(), "/names".into()),
    );
    let key = reader();
    let item = fields::target(&rt.state, &key, "/names/0").item(Some(json!("one")));
    rt.update(|s, tx| go(s, pane_id(s), Page::Module(sample::READER.into()), tx));
    settle(&mut rt, 3);
    assert_eq!(
        press_drawn(&mut rt, &item, |draft| draft
            .list_edit("/names", ListEdit::Remove(0))),
        None
    );
    assert!(rt.state.data.settings.drafts.is_empty());
    let row = fields::target(&rt.state, &key, "/names");
    assert_eq!(
        press_drawn(&mut rt, &row, |draft| draft
            .stage("/names", EditAction::Remove)),
        Some(true),
        "the list's own row is drawn on the module's page"
    );
    assert_eq!(action_at(&rt, "/names"), Some(EditAction::Remove));

    let mut rt = form(
        json!({"rules": {"type": "object", "additionalProperties": {
            "type": "object", "properties": {"on": {"type": "boolean", "title": "On"}}
        }}}),
        json!({"rules": {"web": {"on": true}}}),
        Page::Values(sample::READER.into(), "/rules".into()),
    );
    let entry = edits_value(&rt, "/rules/web");
    let member = edits_value(&rt, "/rules/web/on");
    enter(&mut rt, &entry);
    wait_for(&mut rt, |rt| has_key(rt, &member));
    let on = fields::target(&rt.state, &key, "/rules/web/on");
    enter(&mut rt, &entry);
    wait_for(&mut rt, |rt| !has_key(rt, &member));
    assert_eq!(
        press_drawn(&mut rt, &on, |draft| draft
            .stage("/rules/web/on", EditAction::Set(json!(false)))),
        None,
        "the entry is closed"
    );
    assert!(rt.state.data.settings.drafts.is_empty());
    enter(&mut rt, &entry);
    wait_for(&mut rt, |rt| has_key(rt, &member));
    assert_eq!(
        press_drawn(&mut rt, &on, |draft| draft
            .stage("/rules/web/on", EditAction::Set(json!(false)))),
        Some(true)
    );
    assert_eq!(
        action_at(&rt, "/rules/web/on"),
        Some(EditAction::Set(json!(false)))
    );
}

/// Beside an item the reply wrote wrong, a list keeps its valid items'
/// controls: the bad item has no switch, says the module reported an
/// invalid value and offers Read again; the good one still turns.
#[test]
fn a_switch_list_keeps_its_valid_items_beside_a_malformed_one() {
    let mut rt = form(
        json!({"flags": {"type": "array", "items": {"type": "boolean"}}}),
        json!({"flags": [false, "unknown"]}),
        Page::Values(sample::READER.into(), "/flags".into()),
    );
    let pane = pane_id(&rt.state);
    let good = fields::control_key(pane, "/flags/0");
    assert_eq!(role_of(&rt, &good), Some("switch"));
    assert!(has(
        &rt,
        "Sample reader reported an invalid value for this setting."
    ));
    let again = fields::read_again_key(pane, "/flags/1");
    assert_eq!(role_of(&rt, &again), Some("link"));
    assert!(!has(&rt, "unknown"), "the bad value is never shown");
    enter(&mut rt, &good);
    assert!(
        rt.state.data.settings.drafts[&reader()]
            .working_copy("/flags/0")
            .is_some_and(|value| *value == json!(true)),
        "the good item turned on"
    );
    let bad = fields::control_key(pane, "/flags/1");
    assert_ne!(role_of(&rt, &bad), Some("switch"));
    assert!(has(&rt, words::TAG_UNREADABLE));
}

/// A table keeps its valid cells' controls and their source tags beside a
/// cell the reply wrote wrong: a key set here says Set here, an unset
/// switch offers On and Off and a pick holds exactly that cell, and the
/// bad cell offers Read again.
#[test]
fn a_table_keeps_valid_cells_and_their_sources_beside_a_malformed_one() {
    let mut rt = form(
        json!({
            "limits": {"type":"object", "title":"Output limit", "x-ck-key-kind":"model_ref",
                "x-ck-table":"per_model", "patternProperties":{"^.+$":{"type":"integer", "default":4096}}},
            "streaming": {"type":"object", "title":"Streaming", "x-ck-key-kind":"model_ref",
                "x-ck-table":"per_model", "patternProperties":{"^.+$":{"type":"boolean", "default":true}}}
        }),
        json!({"limits":{"a":10,"b":20,"c":30}, "streaming":{"a":false,"c":"unknown"}}),
        Page::Values(sample::READER.into(), "/limits".into()),
    );
    let pane = pane_id(&rt.state);
    assert!(
        has(&rt, words::TAG_SET_HERE),
        "each set cell says whose it is"
    );
    assert_eq!(
        role_of(&rt, &fields::read_again_key(pane, "/streaming/c")),
        Some("link")
    );
    let limit = edits_value(&rt, "/limits/c");
    type_over(&mut rt, &limit, "40");
    assert_eq!(
        action_at(&rt, "/limits/c"),
        Some(EditAction::Set(json!(40)))
    );
    let unset = edits_value(&rt, "/streaming/b");
    enter(&mut rt, &unset);
    wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, "/streaming/b"),
        Some(EditAction::Set(json!(true))),
        "On, picked by the person"
    );
    assert_eq!(action_at(&rt, "/streaming/c"), None);
}

/// A choice's menu left open while its draft is discarded picks nothing:
/// the pick would otherwise begin a new draft from a menu drawn over the
/// old one.
#[test]
fn a_menu_left_open_over_a_discarded_draft_picks_nothing() {
    let mut rt = form(
        json!({
            "mode": {"type": "string", "enum": ["a", "b", "c"]},
            "limit": {"type": "integer"}
        }),
        json!({"mode": "a", "limit": 1}),
        Page::Module(sample::READER.into()),
    );
    let limit = edits_value(&rt, "/limit");
    type_over(&mut rt, &limit, "2");
    assert_eq!(action_at(&rt, "/limit"), Some(EditAction::Set(json!(2))));
    let mode = edits_value(&rt, "/mode");
    enter(&mut rt, &mode);
    wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    rt.update(|s, tx| {
        assert!(Driver::discard_draft(s, tx.window_key(), &reader()));
    });
    settle(&mut rt, 2);
    assert!(
        rt.state.windows.first().menu.is_some(),
        "the menu is still open"
    );
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert!(
        rt.state.data.settings.drafts.is_empty(),
        "the pick began no draft"
    );
}

/// An entry of named settings is removed from its own settings once it is
/// open, never from the list of entries: the list offers no bin, the open
/// entry offers Remove, by name, and pressing it holds the entry's Remove.
#[test]
fn an_object_rule_is_removed_from_its_opened_entry_not_the_list() {
    let mut rt = form(
        json!({"rules": {"type": "object", "additionalProperties": {
            "type": "object", "properties": {"on": {"type": "boolean", "title": "On"}}
        }}}),
        json!({"rules": {"web": {"on": true}}}),
        Page::Values(sample::READER.into(), "/rules".into()),
    );
    let pane = pane_id(&rt.state);
    let remove = format!("settings-remove-{pane}-/rules/web");
    let entry = edits_value(&rt, "/rules/web");
    wait_for(&mut rt, |rt| has_key(rt, &entry));
    assert!(!has_key(&rt, &remove), "the list of entries has no bin");
    enter(&mut rt, &entry);
    wait_for(&mut rt, |rt| has_key(rt, &remove));
    assert_eq!(role_of(&rt, &remove), Some("button"));
    assert_eq!(label_of(&rt, &remove).as_deref(), Some("Remove web"));
    enter(&mut rt, &remove);
    assert_eq!(action_at(&rt, "/rules/web"), Some(EditAction::Remove));
}

/// Broca's billing group as its pinned census schema declares it. Its
/// charge basis is a map of maps: each provider's key holds a map of
/// sign-in methods, each set to how a run on it is charged.
fn billing() -> Value {
    let raw: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/settings-census/broca.schema.json"
    ))
    .unwrap();
    json!({"billing": raw["properties"]["billing"].clone()})
}

/// The page of Broca's charge basis, with the person's own file setting
/// two providers' rows, and every request the settings driver would send
/// recorded from here on.
fn charge_basis() -> Runtime<App> {
    let mut rt = form(
        billing(),
        json!({"billing": {"charge_basis": {
            "openai": {"api_key": "metered_api"},
            "anthropic": {"oauth": "subscription_included"}
        }}}),
        Page::Values(sample::READER.into(), "/billing/charge_basis".into()),
    );
    rt.update(|s, _| s.settings_reads.calls = Some(Vec::new()));
    rt
}

/// The edits the sample reader's draft holds, each as its path and action.
fn held(rt: &Runtime<App>) -> Vec<(String, EditAction)> {
    rt.state
        .data
        .settings
        .drafts
        .get(&reader())
        .map_or_else(Vec::new, |draft| {
            draft
                .held()
                .iter()
                .map(|edit| (edit.path.clone(), edit.action.clone()))
                .collect()
        })
}

/// A key whose value is itself a map is taken out as any other key the
/// person's file sets: its row offers Remove, by name, and pressing it by
/// pointer or by Return holds exactly one Remove, of the whole key, and
/// asks for no plan.
#[test]
fn a_key_whose_value_is_a_map_has_remove_on_its_row() {
    const OPENAI: &str = "/billing/charge_basis/openai";
    for by_pointer in [true, false] {
        let mut rt = charge_basis();
        let pane = pane_id(&rt.state);
        let row = fields::row_key(pane, OPENAI);
        let remove = format!("settings-remove-{pane}-{OPENAI}");
        wait_for(&mut rt, |rt| has_key(rt, &row));
        assert_eq!(
            label_of(&rt, &remove).as_deref(),
            Some("Remove openai"),
            "the provider's row offers its Remove"
        );
        assert_eq!(role_of(&rt, &remove), Some("button"));
        if by_pointer {
            let at = rect_of(&rt, &remove).unwrap();
            click(&mut rt, at);
            settle(&mut rt, 2);
        } else {
            enter(&mut rt, &remove);
        }
        assert_eq!(
            held(&rt),
            [(OPENAI.to_owned(), EditAction::Remove)],
            "one Remove of the whole key, by pointer: {by_pointer}"
        );
        wait_for(&mut rt, |rt| !has_key(rt, &row));
        assert!(
            has_key(
                &rt,
                &fields::row_key(pane, "/billing/charge_basis/anthropic")
            ),
            "the other provider stays"
        );
        assert!(plans(&rt).is_empty(), "a Remove asks for no plan");
    }
}

/// The Remove on a key whose value is a map acts on the draft it was drawn
/// over and no other: drawn before that draft was discarded, it removes
/// nothing and starts no new draft. Drawn again, it removes the key.
#[test]
fn a_remove_on_a_map_valued_key_drawn_before_its_draft_ended_removes_nothing() {
    const OPENAI: &str = "/billing/charge_basis/openai";
    const ANTHROPIC: &str = "/billing/charge_basis/anthropic";
    let mut rt = charge_basis();
    let pane = pane_id(&rt.state);
    let remove = format!("settings-remove-{pane}-{OPENAI}");
    wait_for(&mut rt, |rt| has_key(rt, &remove));
    // The other provider's Remove begins a draft; the bin on openai's row
    // is drawn over it.
    enter(&mut rt, &format!("settings-remove-{pane}-{ANTHROPIC}"));
    assert_eq!(held(&rt), [(ANTHROPIC.to_owned(), EditAction::Remove)]);
    let drawn = fields::target(&rt.state, &reader(), OPENAI);
    rt.update(|s, tx| {
        assert!(Driver::discard_draft(s, tx.window_key(), &reader()));
    });
    settle(&mut rt, 2);
    let pressed = std::rc::Rc::new(std::cell::Cell::new(None));
    let into = pressed.clone();
    rt.update(move |s, tx| {
        into.set(Some(act_stage(
            s,
            tx.window_key(),
            &drawn,
            EditAction::Remove,
        )));
    });
    settle(&mut rt, 2);
    assert_eq!(pressed.get(), Some(false), "the old press acts on nothing");
    assert!(
        rt.state.data.settings.drafts.is_empty(),
        "and starts no draft"
    );
    assert!(plans(&rt).is_empty());
    wait_for(&mut rt, |rt| has_key(rt, &remove));
    enter(&mut rt, &remove);
    assert_eq!(held(&rt), [(OPENAI.to_owned(), EditAction::Remove)]);
    assert!(plans(&rt).is_empty());
}

/// An ordered list's items move by buttons a pointer and a screen reader
/// use, named for the way and the item, offered only where the item can
/// go; the keyboard presses the same buttons. Add works by keyboard and
/// pointer, and the list's page says it is edited.
#[test]
fn list_items_add_and_move_by_pointer_keyboard_and_screen_reader() {
    let mut rt = names(json!(["one", "two", "three"]));
    let pane = pane_id(&rt.state);
    let down = |i| fields::move_key(pane, "/names", i, 1);
    let up = |i| fields::move_key(pane, "/names", i, -1);
    wait_for(&mut rt, |rt| has_key(rt, &down(0)));
    assert!(!has_key(&rt, &up(0)) && !has_key(&rt, &down(2)));
    assert_eq!(role_of(&rt, &down(0)), Some("button"));
    assert_eq!(
        label_of(&rt, &down(0)).as_deref(),
        Some("Move down: names, 1")
    );
    assert_eq!(label_of(&rt, &up(2)).as_deref(), Some("Move up: names, 3"));

    let at = rect_of(&rt, &down(0)).unwrap();
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert_eq!(
        action_at(&rt, "/names"),
        Some(EditAction::Set(json!(["two", "one", "three"])))
    );
    enter(&mut rt, &down(1));
    assert_eq!(
        action_at(&rt, "/names"),
        Some(EditAction::Set(json!(["two", "three", "one"])))
    );
    assert!(has(&rt, words::TAG_EDITED));

    // Add by keyboard opens the sheet, and its Add stages the typed item
    // at the list's end, its own row taking the keyboard.
    let add = edits_value(&rt, "/names");
    enter(&mut rt, &add);
    let item = super::edits::sheet_value(&mut rt, 0);
    type_over(&mut rt, &item, "four");
    push(&mut rt, Key::Enter);
    let fourth = edits_value(&rt, "/names/3");
    wait_for(&mut rt, |rt| focused(rt, &fourth));
    let four = EditAction::Set(json!(["two", "three", "one", "four"]));
    assert_eq!(action_at(&rt, "/names"), Some(four.clone()));

    // Add by pointer opens it again. A box typed in and emptied is no
    // item, so Add waits; Escape closes the sheet, adding nothing, and
    // gives the keyboard back to Add.
    let at = rect_of(&rt, &add).unwrap();
    click(&mut rt, at);
    settle(&mut rt, 2);
    let item = super::edits::sheet_value(&mut rt, 0);
    type_over(&mut rt, &item, "five");
    assert!(super::edits::sheet_ready(&rt));
    press(
        &mut rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    push(&mut rt, Key::Backspace);
    assert!(!super::edits::sheet_ready(&rt), "an emptied box is no item");
    push(&mut rt, Key::Escape);
    assert!(!super::edits::sheet_open(&rt));
    wait_for(&mut rt, |rt| focused(rt, &add));
    assert_eq!(action_at(&rt, "/names"), Some(four));

    // Typed again, the sheet's Add takes a pointer press too.
    let at = rect_of(&rt, &add).unwrap();
    click(&mut rt, at);
    settle(&mut rt, 2);
    let item = super::edits::sheet_value(&mut rt, 0);
    type_over(&mut rt, &item, "five");
    let at = rect_of(&rt, super::edits::SHEET_ADD).unwrap();
    click(&mut rt, at);
    settle(&mut rt, 2);
    wait_for(&mut rt, |rt| has_key(rt, &edits_value(rt, "/names/4")));
    assert_eq!(
        action_at(&rt, "/names"),
        Some(EditAction::Set(json!([
            "two", "three", "one", "four", "five"
        ])))
    );
}

/// Typing a number past a bound keeps what was typed, marks the row Out
/// of range, and holds nothing a review could send.
#[test]
fn a_number_past_its_bound_is_kept_marked_out_of_range_and_never_reviewed() {
    let mut rt = form(
        json!({"min_length": {"type": "integer", "title": "Minimum text length",
            "minimum": 100, "maximum": 10000}}),
        json!({"min_length": 800}),
        Page::Module(sample::READER.into()),
    );
    let control = edits_value(&rt, "/min_length");
    type_over(&mut rt, &control, "50");
    wait_for(&mut rt, |rt| has(rt, words::TAG_OUT_OF_RANGE));
    let draft = &rt.state.data.settings.drafts[&reader()];
    assert_eq!(draft.typed_text("/min_length"), Some("50"));
    assert_eq!(draft.issues().len(), 1);
    assert!(
        rt.state
            .data
            .settings
            .draft_plan_inputs(&reader())
            .is_none(),
        "Review has nothing to send"
    );
}

/// The words a text box keyed `key` holds.
fn box_text(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.text.clone())
}

/// A time limit the module keeps in milliseconds shows in the largest
/// unit that writes it whole. "90 s" typed key by key stays exactly as
/// typed while the box has the keyboard, and the draft holds 90000, in the
/// unit the module keeps; once the keyboard leaves, the box writes the
/// value as it writes values, and the change Review would send is still
/// 90000 milliseconds.
#[test]
fn settings_a_duration_typed_with_a_unit_is_saved_in_its_declared_unit() {
    let mut rt = form(
        json!({"idle": {"type": "integer", "title": "Close an unused browser after",
            "x-ck-kind": "duration", "x-ck-unit": "ms",
            "minimum": 1, "maximum": 86400000}}),
        json!({"idle": 600000}),
        Page::Module(sample::READER.into()),
    );
    let control = edits_value(&rt, "/idle");
    wait_for(&mut rt, |rt| {
        box_text(rt, &control).as_deref() == Some("10\u{a0}min")
    });
    focus(&mut rt, &control);
    press(
        &mut rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    let mut typed = String::new();
    for key in ["9", "0", " ", "s"] {
        push(&mut rt, Key::Text(key.into()));
        settle(&mut rt, 2);
        typed.push_str(key);
        assert_eq!(box_text(&rt, &control).as_deref(), Some(typed.as_str()));
        assert_eq!(
            rt.state.data.settings.drafts[&reader()].typed_text("/idle"),
            Some(typed.as_str()),
            "nothing rewrites the words while the box has the keyboard"
        );
    }
    assert_eq!(action_at(&rt, "/idle"), Some(EditAction::Set(json!(90000))));

    let away = level_control(&rt);
    focus(&mut rt, &away);
    wait_for(&mut rt, |rt| {
        box_text(rt, &control).as_deref() == Some("90\u{a0}s")
    });
    assert_eq!(
        rt.state.data.settings.drafts[&reader()].typed_text("/idle"),
        None
    );
    assert_eq!(action_at(&rt, "/idle"), Some(EditAction::Set(json!(90000))));
    assert!(
        rt.state
            .data
            .settings
            .draft_plan_inputs(&reader())
            .is_some(),
        "Review sends the change"
    );
}

/// A refresh that brings other values keeps the control with the keyboard
/// and the row the window is at, and the person's typing.
#[test]
fn a_refresh_keeps_focus_the_picked_row_and_the_draft() {
    let mut bench = Bench::new(Setup {
        key: DraftKey::new("demo", Level::User),
        schema: json!({"type": "object", "properties": {
            "limit": {"type": "integer", "title": "Limit", "default": 2},
            "name": {"type": "string", "title": "Name"}
        }}),
        watch: module_watch("demo", 0, false),
        generation: 0,
        shown: (
            json!({"limit": 2, "name": "a"}),
            json!({"/limit": "default", "/name": "user"}),
        ),
        above: (json!({"limit": 2}), json!({"/limit": "default"})),
    });
    let pane = pane_id(&bench.rt.state);
    let limit = fields::control_key(pane, "/limit");
    type_over(&mut bench.rt, &limit, "7");
    let anchor = bench.rt.state.windows.first().panes.settings.anchor.clone();
    let draft = bench.rt.state.data.settings.drafts[&bench.key].clone();
    bench.resync(module_watch("demo", 1, false));
    bench.read(
        1,
        (
            json!({"limit": 2, "name": "b"}),
            json!({"/limit": "default", "/name": "user"}),
        ),
        (json!({"limit": 2}), json!({"/limit": "default"})),
    );
    let key = bench.key.clone();
    wait_for(&mut bench.rt, |rt| {
        let data = &rt.state.data;
        Driver::level_reads(data)
            .shown(&data.settings, &key)
            .and_then(|show| show.value_at("/name"))
            == Some(&json!("b"))
    });
    assert!(focused(&bench.rt, &limit), "the box keeps the keyboard");
    assert_eq!(bench.rt.state.windows.first().panes.settings.anchor, anchor);
    assert_eq!(
        bench.rt.state.data.settings.drafts[&bench.key].held(),
        draft.held()
    );
    assert!(writes(&bench).is_empty());
}

/// AI Model Routing's pinned schema at project A: a route added to the
/// first runner of a task goes out as one Set of the task's whole runner
/// list at its own pointer, every other runner and task as it was. Where
/// that list holds a setting only Everywhere can hold, the change is
/// refused, says why, and Review sends nothing.
#[test]
fn a_list_in_a_list_item_sends_the_whole_outer_list_or_nothing() {
    let striatum: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/settings-census/striatum.schema.json"
    ))
    .unwrap();
    let bench_with = |runners: Value| {
        Bench::new(Setup {
            key: DraftKey::new("striatum", Level::Project("A".into())),
            schema: striatum.clone(),
            watch: module_watch("striatum", 0, false),
            generation: 0,
            shown: (
                json!({"consumers": {
                    "prefrontal.mason": {"runners": runners},
                    "prefrontal.sidekick": {"runners": [{"module": "m3"}]}
                }}),
                json!({
                    "/consumers/prefrontal.mason/runners": "user",
                    "/consumers/prefrontal.sidekick/runners": "user"
                }),
            ),
            above: (json!({}), json!({})),
        })
    };
    let routes = "/consumers/prefrontal.mason/runners/0/routes";

    let mut bench = bench_with(json!([
        {"module": "m1", "routes": ["a"]},
        {"module": "m2", "routes": ["b"]}
    ]));
    let key = bench.key.clone();
    bench.rt.update(move |s, _| {
        assert!(
            s.data
                .settings
                .draft_forms(&key)
                .unwrap()
                .list_edit(routes, ListEdit::Append(json!("c")))
        );
    });
    settle(&mut bench.rt, 2);
    let planned = bench.review();
    assert_eq!(
        planned.edits,
        json!([{
            "module_id": "striatum", "layer": "project", "project_id": "A",
            "path": "/consumers/prefrontal.mason/runners",
            "set": [
                {"module": "m1", "routes": ["a", "c"]},
                {"module": "m2", "routes": ["b"]}
            ]
        }])
    );

    let mut bench = bench_with(json!([
        {"module": "m1", "routes": ["a"], "via_vault": true},
        {"module": "m2"}
    ]));
    let key = bench.key.clone();
    let refused = std::rc::Rc::new(std::cell::RefCell::new(None));
    let into = refused.clone();
    bench.rt.update(move |s, _| {
        let mut forms = s.data.settings.draft_forms(&key).unwrap();
        *into.borrow_mut() = forms.list_refusal(routes);
        assert!(!forms.list_edit(routes, ListEdit::Append(json!("c"))));
    });
    assert!(
        refused
            .borrow()
            .as_deref()
            .is_some_and(|why| why.contains("Require an account credential")),
        "{:?}",
        refused.borrow()
    );
    let key = bench.key.clone();
    bench
        .rt
        .update(move |s, tx| Driver::review_level(s, tx.window_key(), &key));
    settle(&mut bench.rt, 2);
    assert!(writes(&bench).is_empty(), "nothing to review, nothing sent");
}

/// A closed choice the module titles shows each choice by its `oneOf`
/// title and, where the branch gives one, its description, in the menu
/// the row opens.
#[test]
fn a_titled_choice_names_each_choice_and_says_what_it_does() {
    let schema: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-settings-v1/schema-titled-values.reply.json"
    ))
    .unwrap();
    let mut rt = form(
        schema["schema"]["properties"].clone(),
        json!({"flow_install": {"self": "allow"}}),
        Page::Module(sample::READER.into()),
    );
    let control = edits_value(&rt, "/flow_install/self");
    wait_for(&mut rt, |rt| {
        has(rt, "Don\u{2019}t ask") || has(rt, "Don't ask")
    });
    enter(&mut rt, &control);
    wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    wait_for(&mut rt, |rt| has(rt, "Ask me first"));
    assert!(has(&rt, "Require confirmation."));
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, "/flow_install/self"),
        Some(EditAction::Set(json!("ask")))
    );
}
