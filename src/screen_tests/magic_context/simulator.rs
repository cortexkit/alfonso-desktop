//! The Simulator tab against Magic Context's recorded `memories.fit` answers:
//! picking who the list is for, typing a limit (only the newest answer lands, every
//! limit Magic Context takes is asked for, and words that aren't one are refused),
//! the not-ready answer, the stale cursor, two windows typing their own limits, and
//! a look-only window that types a limit and sends nothing. Then the tab's two
//! sides as they stand, at its three window sizes.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::Instant,
};

use alfonso_core::{
    magic_context::{
        place::{Destination, TITLE, Tab},
        simulator::{Answer, OUT_OF_RANGE, Query},
    },
    wire::{Op, context::SessionRef, memories::fit::SAMPLES},
};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime, Tx};
use serde_json::Value;

use super::{focus, key, key_with, open_tab, project, tab_to, until, window_replies};
use crate::{
    screen_tests::{
        rect_of, window_at_scale,
        window_draws::{in_window, two_windows},
    },
    source::magic_context as source,
    state::App,
};

const PROJECT: &str = "pj-atlas";

fn sample(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(SAMPLES)
        .join(format!("{name}.json"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// The sample's reply, naming the project the window asked about.
fn reply(name: &str, edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut body = sample(name)["response"].clone();
    if let Some(result) = body.get_mut("result")
        && result.get("project").is_some()
    {
        result["project"] = PROJECT.into();
    }
    edit(&mut body);
    serde_json::to_vec(&body).unwrap()
}

fn session() -> SessionRef {
    SessionRef {
        harness: "opencode2".into(),
        runner: "thalamus-harness".into(),
        session: "s".into(),
    }
}

/// The sample's answer for a first page, by what the read asked: another
/// limit, the Alfonso's own, or no Alfonso.
fn ranked(params: &Value) -> Vec<u8> {
    if let Some(budget) = params["budget_tokens"].as_u64() {
        reply("memories-fit-override", |body| {
            body["result"]["limit"]["tokens"] = budget.into();
        })
    } else if params.get("session").is_some() {
        reply("memories-fit-project-limit", |_| {})
    } else {
        reply("memories-fit-estimate", |_| {})
    }
}

/// Every first page and the Alfonso's head from the samples.
fn answers(op: Op, params: &Value) -> Option<Vec<u8>> {
    match op {
        Op::McMemoriesFit if params.get("cursor").is_none() => Some(ranked(params)),
        Op::McContextHead => Some(reply("head", |_| {})),
        _ => None,
    }
}

type Calls = Rc<RefCell<Vec<(Op, Value)>>>;

/// Gives the sample project one Alfonso, at home in the chat the samples
/// name.
fn home(s: &mut App) -> String {
    for agent in &mut s.model.agents {
        if agent.project_id.as_deref() == Some(PROJECT) {
            agent.project_id = None;
        }
    }
    let agent = &mut s.model.agents[0];
    agent.project_id = Some(PROJECT.into());
    let (id, name) = (agent.id.clone(), agent.name.clone());
    let key = ("opencode2".to_owned(), "s".to_owned());
    s.data.residences.rows.insert(
        id.clone(),
        serde_json::from_value(serde_json::json!({
            "agentId": id, "activity": "idle",
            "residence": {"harness": key.0, "session": key.1, "state": "active"},
        }))
        .unwrap(),
    );
    s.data.runners.answered(
        key,
        Ok(Some("thalamus-harness".into())),
        None,
        Instant::now(),
    );
    name
}

/// A window on the sample project's Simulator tab, with every call it makes
/// recorded and answered by `answer` first, then by the recorded replies.
fn simulator(
    mut answer: impl FnMut(Op, &Value) -> Option<Vec<u8>> + 'static,
    look_only: bool,
) -> (Runtime<App>, Calls, String) {
    let calls = Calls::default();
    let log = calls.clone();
    let (mut rt, _) = window_replies(move |op, params| {
        log.borrow_mut().push((op, params.clone()));
        answer(op, params).or_else(|| source::recorded_call(op, params))
    });
    let name = Rc::new(RefCell::new(String::new()));
    let out = name.clone();
    rt.update(move |s, _| {
        *out.borrow_mut() = home(s);
        if look_only {
            s.windows.first_mut().gate.look_only();
        }
    });
    project(&mut rt);
    open_tab(&mut rt, "Simulator");
    let name = name.borrow().clone();
    (rt, calls, name)
}

fn band_head(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("mc-sim-band-head") && !e.exiting)
        .and_then(|e| e.text)
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn fit_reads(calls: &Calls) -> Vec<Value> {
    calls
        .borrow()
        .iter()
        .filter(|(op, _)| *op == Op::McMemoriesFit)
        .map(|(_, params)| params.clone())
        .collect()
}

fn query(session: Option<SessionRef>, budget: Option<u32>) -> Query {
    Query {
        project: PROJECT.into(),
        session,
        budget,
    }
}

const FIELD: &str = "mc-sim-limit";
const ERROR: &str = "mc-sim-limit-error";

/// The words in the first window's limit field.
fn field_words(rt: &Runtime<App>) -> String {
    rt.state.windows.first().magic.simulator.field.text.clone()
}

/// Puts the keyboard in the limit's field and types `typed` over its words
/// a key at a time, as the person types, without pressing Return.
fn retype(rt: &mut Runtime<App>, typed: &str) {
    tab_to(rt, FIELD);
    key_with(
        rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    key(rt, Key::Backspace);
    for letter in typed.chars() {
        key(rt, Key::Text(letter.to_string()));
    }
}

/// Types `typed` in the limit's field and presses Return.
fn enter_limit(rt: &mut Runtime<App>, typed: &str) {
    retype(rt, typed);
    key(rt, Key::Enter);
}

/// The accessibility node the window gives the element keyed `key`.
fn spoken(rt: &Runtime<App>, key: &str) -> Value {
    fn at(node: &Value, key: &str) -> Option<Value> {
        if node["key"].as_str() == Some(key) {
            return Some(node.clone());
        }
        node["children"]
            .as_array()?
            .iter()
            .find_map(|child| at(child, key))
    }
    at(&rt.accessibility_json(), key)
        .unwrap_or_else(|| panic!("{key} is in the accessibility tree"))
}

fn has_state(node: &Value, state: &str) -> bool {
    node["states"]
        .as_array()
        .is_some_and(|states| states.iter().any(|held| held == state))
}

/// The limits the ranking reads asked for, in the order they were sent.
fn budgets(calls: &Calls) -> Vec<u64> {
    fit_reads(calls)
        .iter()
        .filter_map(|params| params["budget_tokens"].as_u64())
        .collect()
}

#[test]
fn simulator_shows_what_the_picked_alfonso_gets_then_a_limit_with_none() {
    let (mut rt, calls, name) = simulator(answers, false);
    let gets = format!("{name} gets 4 of this project\u{2019}s 6 memories.");
    until(&mut rt, |rt| {
        band_head(rt).as_deref() == Some(gets.as_str())
    });
    // What it has now comes from its head: one memory, two changes since.
    until(&mut rt, |rt| {
        shows(
            rt,
            "Chosen at 22:13, when its context was last rebuilt. It has 1 of these now; the other 3 reach it at its next rebuild.",
        )
    });
    assert!(shows(
        &rt,
        "Since then it has also had 2 memories added or changed, as their own short list with room of its own (up to 1,125 tokens, a quarter of the pool)."
    ));
    let first = fit_reads(&calls);
    assert!(
        first
            .iter()
            .all(|params| params["session"] == serde_json::to_value(session()).unwrap()),
        "the Fonso's list is counted with its own session: {first:?}"
    );
    tab_to(&mut rt, "mc-sim-who");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| focus(rt).as_deref() == Some("picker-find"));
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        band_head(rt).as_deref()
            == Some("A Fonso of this project would get about 4 of its 6 memories.")
    });
    assert!(shows(
        &rt,
        "Sizes are estimates. Each model counts tokens a little differently, so the last few can differ for a real Fonso."
    ));
    let later = fit_reads(&calls);
    assert!(
        later[first.len()..]
            .iter()
            .any(|params| params.get("session").is_none()),
        "no Fonso reads without a session: {later:?}"
    );
}

#[test]
fn simulator_lands_only_the_newest_limit() {
    let (mut rt, calls, name) = simulator(answers, false);
    let gets = format!("{name} gets 4 of this project\u{2019}s 6 memories.");
    until(&mut rt, |rt| {
        band_head(rt).as_deref() == Some(gets.as_str())
    });
    // The project's limit in the samples is 500. 1,000 is typed, then
    // 1,500; the answer for 1,000 is held back and handed in after the one
    // for 1,500, as a slow answer would arrive.
    rt.update(|s, _| {
        source::hold_answers(s, |op, params| {
            op == Op::McMemoriesFit && params["budget_tokens"] == 1_000
        })
    });
    enter_limit(&mut rt, "1000");
    until(&mut rt, |rt| {
        rt.state.windows.first().magic.simulator.limit == Some(1_000)
    });
    enter_limit(&mut rt, "1500");
    let at = format!("At 1,500 tokens, {name} would get 5 of this project\u{2019}s 6 memories.");
    until(&mut rt, |rt| band_head(rt).as_deref() == Some(at.as_str()));
    assert!(
        budgets(&calls).contains(&1_000),
        "the limit of 1,000 was read"
    );
    rt.update(|s, _| source::release_held(s));
    // One frame takes the held answer in; a ranking no window shows is let
    // go of only at the next, so this is when a wrongly taken answer shows.
    rt.frame(1. / 60.);
    let held = &rt.state.data.magic_context.simulator;
    assert!(
        held.answer(&query(Some(session()), Some(1_000))).is_none(),
        "the answer for 1,000 came after the limit moved on, and did not land"
    );
    for _ in 0..5 {
        rt.frame(1. / 60.);
    }
    assert_eq!(band_head(&rt).as_deref(), Some(at.as_str()));
    let held = &rt.state.data.magic_context.simulator;
    assert!(held.ranking(&query(Some(session()), Some(1_500))).is_some());
}

/// Every limit Magic Context takes is asked for as typed: the smallest, the
/// highest the limit could once be set to (20,000), past it, and the
/// largest. The field shows each grouped in threes once Return takes it.
/// The Tab order goes from who straight to the field, and a screen reader
/// hears the field with the saved limit.
#[test]
fn simulator_asks_for_every_limit_magic_context_takes() {
    let (mut rt, calls, name) = simulator(answers, false);
    let gets = format!("{name} gets 4 of this project\u{2019}s 6 memories.");
    until(&mut rt, |rt| {
        band_head(rt).as_deref() == Some(gets.as_str())
    });
    tab_to(&mut rt, "mc-sim-who");
    key(&mut rt, Key::Tab);
    assert_eq!(
        focus(&rt).as_deref(),
        Some(FIELD),
        "Tab goes from who to the field"
    );
    key_with(
        &mut rt,
        Key::Tab,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(focus(&rt).as_deref(), Some("mc-sim-who"));
    assert_eq!(field_words(&rt), "500");
    let field = spoken(&rt, FIELD);
    assert_eq!(field["name"], "Limit in tokens", "{field}");
    assert_eq!(field["description"], "Setting: 500 tokens", "{field}");
    assert!(!has_state(&field, "invalid"), "{field}");
    let side = rect_of(&rt, "mc-sim-side").unwrap();
    assert!(
        rt.elements()
            .iter()
            .all(|e| e.exiting || e.role != "slider" || !inside(e.rect, side)),
        "the side has no slider"
    );
    for (typed, limit, words) in [
        ("500", 500, "500"),
        ("20000", 20_000, "20,000"),
        ("30000", 30_000, "30,000"),
        ("20.000", 20_000, "20,000"),
        ("4294967295", u64::from(u32::MAX), "4,294,967,295"),
    ] {
        enter_limit(&mut rt, typed);
        let at =
            format!("At {words} tokens, {name} would get 5 of this project\u{2019}s 6 memories.");
        let head = if limit == 500 { gets.clone() } else { at };
        until(&mut rt, |rt| {
            band_head(rt).as_deref() == Some(head.as_str())
        });
        assert_eq!(field_words(&rt), words, "{typed:?} is shown grouped");
        assert!(rect_of(&rt, ERROR).is_none(), "{typed:?} is a limit");
        assert_eq!(
            rt.state.windows.first().magic.simulator.limit,
            Some(limit as u32),
            "{typed:?}"
        );
        if limit != 500 {
            assert!(budgets(&calls).contains(&limit), "{typed:?} was asked for");
        }
    }
    // The largest limit fits in the field, its unit after it.
    let input = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(FIELD))
        .expect("the field is drawn");
    let [shown_w, _] = input.text_size.expect("the field's words are laid out");
    assert!(
        shown_w <= input.rect[2] - input.inset[0] - input.inset[2],
        "the field's {shown_w}-point words fit its {:?}",
        input.rect
    );
    let field_box = rect_of(&rt, "mc-sim-limit-box").unwrap();
    drawn_words(&rt, "tokens", field_box);
    assert!(
        budgets(&calls)
            .iter()
            .all(|&budget| (500..=u64::from(u32::MAX)).contains(&budget)),
        "every limit asked for is one Magic Context takes: {:?}",
        budgets(&calls)
    );
}

/// Words that aren't a limit Magic Context takes are never asked for and
/// never moved to the nearest limit that is. Nothing is said while they're
/// typed; once Return takes them the field keeps them, its edge in the
/// danger colour and marked for a screen reader, with a line under it
/// saying what it takes. The list stays at the last limit that was one,
/// which its headline names. Emptied, the field goes back to that limit.
#[test]
fn simulator_field_refuses_words_that_are_not_a_limit() {
    let (mut rt, calls, name) = simulator(answers, false);
    let gets = format!("{name} gets 4 of this project\u{2019}s 6 memories.");
    until(&mut rt, |rt| {
        band_head(rt).as_deref() == Some(gets.as_str())
    });
    enter_limit(&mut rt, "1500");
    let at = format!("At 1,500 tokens, {name} would get 5 of this project\u{2019}s 6 memories.");
    until(&mut rt, |rt| band_head(rt).as_deref() == Some(at.as_str()));
    let asked = budgets(&calls);
    for typed in ["499", "1.5", "1,5", "4.00.0", "20,00", "-600", "ten"] {
        retype(&mut rt, typed);
        assert!(
            rect_of(&rt, ERROR).is_none(),
            "{typed:?} is still being typed, so nothing is said yet"
        );
        key(&mut rt, Key::Enter);
        until(&mut rt, |rt| rect_of(rt, ERROR).is_some());
        assert!(shows(&rt, OUT_OF_RANGE));
        assert_eq!(field_words(&rt), typed, "the field keeps the words");
        let field = spoken(&rt, FIELD);
        assert!(has_state(&field, "invalid"), "{field}");
        assert_eq!(field["description"], OUT_OF_RANGE, "{field}");
        let error = spoken(&rt, ERROR);
        assert_eq!(error["role"], "status", "{error}");
        let danger = rt.state.palette.danger;
        for _ in 0..120 {
            if field_edge(&rt) == Some(danger) {
                break;
            }
            rt.frame(1. / 60.);
        }
        assert_eq!(
            field_edge(&rt),
            Some(danger),
            "the field's edge takes the danger colour"
        );
        for _ in 0..10 {
            rt.frame(1. / 60.);
        }
        assert_eq!(
            band_head(&rt).as_deref(),
            Some(at.as_str()),
            "the list stays at the last limit after {typed:?}"
        );
        let [error_at, band] = [ERROR, "mc-sim-band"].map(|key| rect_of(&rt, key).unwrap());
        assert!(
            error_at[1] + error_at[3] <= band[1] + 0.5,
            "the line stands above the band, apart from its result"
        );
        assert_eq!(rt.state.windows.first().magic.simulator.limit, Some(1_500));
    }
    assert_eq!(budgets(&calls), asked, "none of them was asked for");
    // A number past the largest limit is refused too. Its first digits
    // each made a limit Magic Context takes while it was typed, and the
    // list followed them; the last of them stays.
    enter_limit(&mut rt, "4294967296");
    until(&mut rt, |rt| rect_of(rt, ERROR).is_some());
    assert_eq!(field_words(&rt), "4294967296");
    let at =
        format!("At 429,496,729 tokens, {name} would get 5 of this project\u{2019}s 6 memories.");
    until(&mut rt, |rt| band_head(rt).as_deref() == Some(at.as_str()));
    assert!(
        budgets(&calls)
            .iter()
            .all(|&budget| (500..=u64::from(u32::MAX)).contains(&budget)),
        "only limits Magic Context takes were asked for: {:?}",
        budgets(&calls)
    );
    // Emptied, the field goes back to the limit shown and says nothing.
    enter_limit(&mut rt, "");
    until(&mut rt, |rt| {
        field_words(rt) == "429,496,729" && rect_of(rt, ERROR).is_none()
    });
    assert!(!has_state(&spoken(&rt, FIELD), "invalid"));
    let rule = rt.state.palette.control_rule;
    for _ in 0..120 {
        if field_edge(&rt) == Some(rule) {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert_eq!(
        field_edge(&rt),
        Some(rule),
        "the field's edge is plain again"
    );
}

/// The colour of the edge drawn round the limit's field: the border of the
/// smallest box with one that holds the field.
fn field_edge(rt: &Runtime<App>) -> Option<rune::Color> {
    let field = rect_of(rt, "mc-sim-limit-box")?;
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.border_color.is_some() && inside(field, e.rect))
        .min_by(|a, b| (a.rect[2] * a.rect[3]).total_cmp(&(b.rect[2] * b.rect[3])))
        .and_then(|e| e.border_color)
}

#[test]
fn simulator_reads_again_after_magic_context_is_not_ready() {
    let first = Rc::new(Cell::new(true));
    let (mut rt, calls, name) = simulator(
        move |op, params| match op {
            Op::McMemoriesFit if first.replace(false) => {
                Some(reply("memories-fit-not-ready", |_| {}))
            }
            _ => answers(op, params),
        },
        false,
    );
    until(&mut rt, |rt| shows(rt, "Reading\u{2026}"));
    assert!(
        !shows(&rt, alfonso_core::magic_context::READ_FAILED),
        "not ready is not a failure"
    );
    assert_eq!(fit_reads(&calls).len(), 1, "it waits before asking again");
    // The saved limit isn't known yet: a dash stands beside the field, the
    // field is empty and a screen reader hears no saved limit with it.
    assert!(shows_within(&rt, "\u{2014}", "mc-sim-setting"));
    assert_eq!(field_words(&rt), "");
    assert!(spoken(&rt, FIELD)["description"].is_null());
    // Magic Context asked for two seconds.
    rt.frame(2.1);
    let gets = format!("{name} gets 4 of this project\u{2019}s 6 memories.");
    until(&mut rt, |rt| {
        band_head(rt).as_deref() == Some(gets.as_str())
    });
    assert_eq!(fit_reads(&calls).len(), 2);
    assert!(shows_within(&rt, "500", "mc-sim-setting"));
}

#[test]
fn simulator_starts_the_list_again_when_its_cursor_is_stale() {
    let first_page = Rc::new(Cell::new(true));
    let stale = Rc::new(Cell::new(true));
    let (mut rt, calls, _) = simulator(
        move |op, params| match op {
            Op::McMemoriesFit if params.get("cursor").is_some() => {
                if stale.replace(false) {
                    Some(reply("memories-fit-stale-cursor", |_| {}))
                } else {
                    Some(reply("memories-fit-page-2", |_| {}))
                }
            }
            Op::McMemoriesFit if params.get("session").is_some() => {
                if first_page.replace(false) {
                    Some(reply("memories-fit-page-1", |_| {}))
                } else {
                    Some(reply("memories-fit-project-limit", |_| {}))
                }
            }
            _ => answers(op, params),
        },
        false,
    );
    // The whole list, read again from the first page: the six memories.
    until(&mut rt, |rt| {
        rt.state
            .data
            .magic_context
            .simulator
            .ranking(&query(Some(session()), None))
            .is_some_and(|ranking| ranking.fit.candidates.len() == 6 && ranking.fit.next.is_none())
    });
    assert!(rect_of(&rt, "mc-sim-row-1").is_some());
    let reads = fit_reads(&calls);
    let cursor_at = reads
        .iter()
        .position(|params| params.get("cursor").is_some())
        .expect("the second page was asked for");
    assert!(
        reads[cursor_at + 1..]
            .iter()
            .any(|params| params.get("cursor").is_none()),
        "after the stale cursor the list starts from the first page: {reads:?}"
    );
    let held = &rt.state.data.magic_context.simulator;
    let ranking = held.ranking(&query(Some(session()), None)).unwrap();
    assert_eq!(ranking.fit.candidates.len(), 6);
}

#[test]
fn simulator_in_a_look_only_window_moves_everything_and_sends_nothing() {
    let (mut rt, calls, name) = simulator(answers, true);
    crate::gate::take_attempted();
    let gets = format!("{name} gets 4 of this project\u{2019}s 6 memories.");
    until(&mut rt, |rt| {
        band_head(rt).as_deref() == Some(gets.as_str())
    });
    let opened = calls.borrow().len();
    enter_limit(&mut rt, "30000");
    until(&mut rt, |rt| rect_of(rt, "mc-sim-settings").is_some());
    // Words that aren't a limit are refused in a look-only window as in
    // any other, and the next limit typed takes their place.
    enter_limit(&mut rt, "499");
    until(&mut rt, |rt| rect_of(rt, ERROR).is_some());
    enter_limit(&mut rt, "7500");
    until(&mut rt, |rt| {
        rt.state.windows.first().magic.simulator.limit == Some(7_500)
            && rect_of(rt, ERROR).is_none()
    });
    let ops: Vec<Op> = calls.borrow()[opened..].iter().map(|(op, _)| *op).collect();
    assert!(
        ops.iter().all(|op| matches!(
            op,
            Op::McMemoriesFit
                | Op::McContextHead
                | Op::McMemoriesGet
                | Op::McMemoriesStats
                | Op::McDreamerStatus
        )),
        "the tab only reads: {ops:?}"
    );
    assert!(
        crate::gate::take_attempted().is_empty(),
        "nothing passed the input gate"
    );
}

/// The samples' answers, with the project's saved limit at `tokens`.
fn saved_at(tokens: u64) -> impl FnMut(Op, &Value) -> Option<Vec<u8>> {
    move |op, params| match op {
        Op::McMemoriesFit
            if params.get("cursor").is_none()
                && params.get("budget_tokens").is_none()
                && params.get("session").is_some() =>
        {
            Some(reply("memories-fit-project-limit", |body| {
                body["result"]["limit"]["tokens"] = tokens.into();
            }))
        }
        _ => answers(op, params),
    }
}

/// Whether `words` are drawn within the element keyed `key`.
fn shows_within(rt: &Runtime<App>, words: &str, key: &str) -> bool {
    rect_of(rt, key).is_some_and(|within| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(words) && inside(e.rect, within))
    })
}

/// A saved limit above the most the limit could once be set to shows as it
/// is, in the field and beside it, and nothing is read at another limit.
/// Typing it back after another limit shows the list at the setting again.
#[test]
fn simulator_shows_a_saved_limit_above_the_former_highest_as_it_is() {
    let (mut rt, calls, name) = simulator(saved_at(30_000), false);
    let gets = format!("{name} gets 4 of this project\u{2019}s 6 memories.");
    until(&mut rt, |rt| {
        band_head(rt).as_deref() == Some(gets.as_str()) && field_words(rt) == "30,000"
    });
    assert!(shows_within(&rt, "Setting", "mc-sim-setting"));
    assert!(shows_within(&rt, "30,000", "mc-sim-setting"));
    assert_eq!(spoken(&rt, FIELD)["description"], "Setting: 30,000 tokens");
    assert!(
        budgets(&calls).is_empty(),
        "nothing was read at another limit: {:?}",
        budgets(&calls)
    );
    assert_eq!(rt.state.windows.first().magic.simulator.limit, None);
    enter_limit(&mut rt, "1500");
    let at = format!("At 1,500 tokens, {name} would get 5 of this project\u{2019}s 6 memories.");
    until(&mut rt, |rt| {
        band_head(rt).as_deref() == Some(at.as_str()) && rect_of(rt, "mc-sim-settings").is_some()
    });
    assert!(
        shows_within(&rt, "30,000", "mc-sim-setting"),
        "the saved limit stays beside the field"
    );
    enter_limit(&mut rt, "30,000");
    until(&mut rt, |rt| {
        band_head(rt).as_deref() == Some(gets.as_str()) && rect_of(rt, "mc-sim-settings").is_none()
    });
    assert_eq!(field_words(&rt), "30,000");
}

/// Typing left in the field goes when the tab starts afresh: the window
/// showing another place and then the project again shows the saved limit,
/// and the words left are never read at, nor taken when the field loses
/// the keyboard as the tab goes. While the person types, a new answer for
/// the saved limit changes what stands beside the field and leaves their
/// words alone, and the list follows the new saved limit rather than
/// reading at the old one, which the field held when the keyboard selected
/// its words.
#[test]
fn simulator_typing_goes_when_the_tab_starts_afresh() {
    let (mut rt, calls, name) = simulator(answers, false);
    let gets = format!("{name} gets 4 of this project\u{2019}s 6 memories.");
    until(&mut rt, |rt| {
        band_head(rt).as_deref() == Some(gets.as_str())
    });
    let asked = budgets(&calls);
    retype(&mut rt, "75");
    assert_eq!(field_words(&rt), "75");
    rt.update(|s, _| {
        let held = &mut s.data.magic_context.simulator;
        let setting = query(Some(session()), None);
        let mut ranking = held
            .ranking(&setting)
            .expect("the saved limit is read")
            .clone();
        ranking.fit.limit.tokens = 4_000;
        held.set(setting, Answer::Ranked(Box::new(ranking)));
    });
    until(&mut rt, |rt| shows_within(rt, "4,000", "mc-sim-setting"));
    assert_eq!(field_words(&rt), "75", "the person's words stay");
    assert!(rect_of(&rt, ERROR).is_none());
    rt.update(|s, tx| {
        s.change_magic(tx.window_key(), |view, pages| {
            view.select(Destination::You, pages);
        });
        s.wake_for_poll();
    });
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
    rt.update(|s, tx| {
        s.change_magic(tx.window_key(), |view, pages| {
            view.select(Destination::Project(PROJECT.into()), pages);
            view.select_tab(Tab::Simulator);
        });
        s.wake_for_poll();
    });
    until(&mut rt, |rt| {
        band_head(rt).as_deref() == Some(gets.as_str()) && field_words(rt) != "75"
    });
    let sim = &rt.state.windows.first().magic.simulator;
    assert!(!sim.typing && sim.limit.is_none() && sim.rejected.is_none());
    let saved = rt
        .state
        .data
        .magic_context
        .simulator
        .ranking(&query(Some(session()), None))
        .unwrap()
        .fit
        .limit
        .tokens;
    assert_eq!(
        field_words(&rt),
        alfonso_core::model::number(saved as f64),
        "the field shows the saved limit again"
    );
    assert!(rect_of(&rt, ERROR).is_none());
    assert_eq!(
        budgets(&calls),
        asked,
        "nothing was read: not at the words left, nor at the saved limit the field showed before it changed"
    );
}

/// Frames both windows until `ready` holds, for thirty seconds at most.
fn until_both(rt: &mut Runtime<App>, b: &str, what: &str, ready: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + std::time::Duration::from_secs(30);
    loop {
        rt.frame(1. / 60.);
        rt.with_window(b, |window| window.frame(1. / 60.));
        if ready(&rt.state) {
            return;
        }
        assert!(Instant::now() < deadline, "{what}");
    }
}

/// Types `typed` over the limit field's words in the window `which` (the
/// first window when `None`) and presses Return there.
fn enter_limit_in(rt: &mut Runtime<App>, which: Option<&str>, typed: &str) {
    let press = |rt: &mut Runtime<App>, key: Key, mods: Mods| {
        let event = KeyEvent { key, mods };
        match which {
            None => {
                rt.key(event);
                rt.frame(0.);
            }
            Some(window) => {
                rt.with_window(window, |runtime| {
                    runtime.key(event);
                    runtime.frame(0.);
                })
                .expect("the window is open");
            }
        }
    };
    let focus_field = |_: &mut App, tx: &mut Tx| tx.focus(FIELD, true);
    match which {
        None => rt.update(focus_field),
        Some(window) => in_window(rt, window, focus_field),
    }
    for _ in 0..2 {
        rt.frame(0.);
        if let Some(window) = which {
            rt.with_window(window, |runtime| runtime.frame(0.));
        }
    }
    let cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    press(rt, Key::Command('a'), cmd);
    press(rt, Key::Backspace, Mods::default());
    for letter in typed.chars() {
        press(rt, Key::Text(letter.to_string()), Mods::default());
    }
    press(rt, Key::Enter, Mods::default());
}

/// Two windows on the project's Simulator each keep their own limit: a
/// limit typed in one, and words refused in the other, leave the other
/// window's field, list and line as they were.
#[test]
fn two_windows_on_the_simulator_type_their_own_limits() {
    let (mut rt, b) = two_windows();
    let calls = Calls::default();
    let log = calls.clone();
    rt.update(move |s, _| {
        source::record_window(
            s,
            Box::new(move |op, params| {
                log.borrow_mut().push((op, params.clone()));
                answers(op, &params).or_else(|| source::recorded_call(op, &params))
            }),
        );
        home(s);
    });
    let show = |s: &mut App, tx: &mut Tx| {
        s.open_view_keyed(TITLE, tx);
        s.change_magic(tx.window_key(), |view, pages| {
            view.select(Destination::Project(PROJECT.into()), pages);
            view.select_tab(Tab::Simulator);
        });
        s.wake_for_poll();
    };
    rt.update(show);
    in_window(&mut rt, &b, show);
    let b_key = Some(b.as_str());
    let held = |s: &App, which: Option<&str>| {
        let sim = &s.windows.get(which).magic.simulator;
        (sim.limit, sim.field.text.clone(), sim.rejected.clone())
    };
    until_both(&mut rt, &b, "both fields show the saved limit", |s| {
        held(s, None).1 == "500" && held(s, b_key).1 == "500"
    });
    enter_limit_in(&mut rt, None, "30000");
    until_both(&mut rt, &b, "the first window reads at 30,000", |s| {
        held(s, None).0 == Some(30_000) && budgets(&calls).contains(&30_000)
    });
    assert_eq!(
        held(&rt.state, b_key),
        (None, "500".into(), None),
        "the first window's limit left the second alone"
    );
    enter_limit_in(&mut rt, b_key, "499");
    until_both(&mut rt, &b, "the second window refuses 499", |s| {
        held(s, b_key).2.as_deref() == Some("499")
    });
    let says = rt
        .with_window(&b, |window| {
            crate::screen_tests::settle(window, 3);
            rect_of(window, ERROR).is_some()
        })
        .expect("the second window is open");
    assert!(says, "the second window says its words aren't a limit");
    crate::screen_tests::settle(&mut rt, 3);
    assert!(
        rect_of(&rt, ERROR).is_none(),
        "the first window says nothing of the second's words"
    );
    assert_eq!(
        held(&rt.state, None),
        (Some(30_000), "30,000".into(), None),
        "the second window's words left the first alone"
    );
    assert_eq!(held(&rt.state, b_key).0, None);
    assert!(!budgets(&calls).contains(&499));
}

/// The tab's body under the page's heading at three window sizes (980 by 640, 1280
/// by 800 and 1728 by 1080): the window, and the width and height the page leaves
/// the tab under its header.
const BODIES: [(u32, f32, f32); 3] = [(980, 728., 493.), (1280, 1028., 653.), (1728, 1476., 933.)];

/// The tab's body as the window lays it out: from the left side's corner to
/// the list's far edge.
fn body(rt: &Runtime<App>) -> [f32; 4] {
    let side = rect_of(rt, "mc-sim-side").expect("the left side is drawn");
    let list = rect_of(rt, "mc-sim-list").expect("the list is drawn");
    [side[0], side[1], list[0] + list[2] - side[0], side[3]]
}

/// Open the real window rather than scaling it to compensate for the rail.
/// The reference crop excludes the bottom three points of the sheet.
fn sized_to(width: f32, height: f32, scale: f32) -> (Runtime<App>, (f32, f32)) {
    use source::simulator::{Story, scene};

    let size = (width + 252., height + 147.);
    let mut rt = window_at_scale(size, scale);
    rt.update(|s, _| scene(s, Story::Rest));
    until(&mut rt, |rt| rect_of(rt, "mc-sim-row-1").is_some());
    let [x, y, w, h] = body(&rt);
    assert!(
        (x - 241.).abs() < 0.25 && (y - 111.).abs() < 0.25,
        "origin: {x}, {y}"
    );
    assert!(
        (w - width).abs() < 0.25 && (h - height - 3.).abs() < 0.25,
        "body: {w} × {h}"
    );
    (rt, size)
}

fn inside([x, y, w, h]: [f32; 4], [wx, wy, ww, wh]: [f32; 4]) -> bool {
    x >= wx - 0.5 && y >= wy - 0.5 && x + w <= wx + ww + 0.5 && y + h <= wy + wh + 0.5
}

/// Where the words `words` are drawn within `within`.
fn drawn_words(rt: &Runtime<App>, words: &str, within: [f32; 4]) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(words) && inside(e.rect, within))
        .map(|e| e.rect)
        .unwrap_or_else(|| panic!("{words:?} is drawn within {within:?}"))
}

/// The box of a keyed control with its one-point edge, which stands
/// outside the keyed element.
fn outer([x, y, w, h]: [f32; 4]) -> [f32; 4] {
    [x - 1., y - 1., w + 2., h + 2.]
}

fn middle([_, y, _, h]: [f32; 4]) -> f32 {
    y + h / 2.
}

fn near(found: f32, wanted: f32, what: String) {
    assert!(
        (found - wanted).abs() <= 1.,
        "{what} is at {found}, where the design has {wanted}"
    );
}

/// At each of the tab's sizes: the controls stacked down a grey side two fifths
/// wide (430 points at most) at a 20-point inset, the band under them, a rule, and
/// the list beside them at a 24-point inset. The controls no longer stand in one
/// row across the top, and the band is no longer the list's first row. The limit is
/// a number field alone, with no slider: it stands at the side's inset, the saved
/// limit 12 points after it.
#[test]
fn simulator_stands_its_controls_and_band_beside_the_list() {
    for (window, width, height) in BODIES {
        let (rt, _) = sized_to(width, height, 1.);
        let at = |what: &str| format!("{what} at {window}");
        let [x, y, w, _] = body(&rt);
        let side = rect_of(&rt, "mc-sim-side").unwrap();
        let list = rect_of(&rt, "mc-sim-list").unwrap();
        near(
            side[2],
            ((w - 1.) * 0.4).min(430.),
            at("the left side's width"),
        );
        near(
            list[0],
            side[0] + side[2] + 1.,
            at("the list, past the rule"),
        );
        let (inset, end) = (x + 20., x + side[2] - 20.);
        // Who, and the limit under it: each caption over its control.
        let seen_by = drawn_words(&rt, "Seen by", side);
        let who = outer(rect_of(&rt, "mc-sim-who").unwrap());
        let limit = drawn_words(&rt, "Limit", side);
        let field = outer(rect_of(&rt, "mc-sim-limit-box").unwrap());
        let setting = rect_of(&rt, "mc-sim-setting").unwrap();
        near(seen_by[0], inset, at("Seen by"));
        near(middle(seen_by), y + 35., at("Seen by's middle"));
        near(who[0], inset, at("the who control"));
        near(who[1], y + 51., at("the who control's top"));
        near(who[2], 168., at("the who control's width"));
        near(who[3], 28., at("the who control's height"));
        near(limit[0], inset, at("Limit"));
        near(middle(limit), y + 109., at("Limit's middle"));
        assert!(
            rect_of(&rt, "mc-sim-limit-track").is_none(),
            "no slider at {window}"
        );
        near(field[0], inset, at("the field"));
        near(middle(field), y + 139., at("the field's middle"));
        near(field[2], 112., at("the field's width"));
        near(field[3], 28., at("the field's height"));
        near(
            setting[0],
            field[0] + field[2] + 12.,
            at("the saved limit after the field"),
        );
        near(
            middle(setting),
            middle(field),
            at("the saved limit beside the field"),
        );
        assert!(
            setting[0] + setting[2] <= end + 0.5,
            "the saved limit stays inside the side at {window}"
        );
        drawn_words(&rt, "Setting", setting);
        drawn_words(&rt, "4,000", setting);
        assert!(
            limit[1] > who[1] + who[3] && field[1] > who[1] + who[3],
            "the limit stands under who, not beside it, at {window}"
        );
        // The band under the controls, on the left side: the headline,
        // the bar across the side's inset, the legend down it.
        let band = rect_of(&rt, "mc-sim-band").unwrap();
        assert!(
            band[0] + band[2] <= list[0] && band[1] >= field[1] + field[3],
            "the band stands under the controls on the left side at {window}: {band:?}"
        );
        let head = rect_of(&rt, "mc-sim-band-head").unwrap();
        near(head[0], inset, at("the headline"));
        near(head[1], y + 172.9, at("the headline's top"));
        let bar = rect_of(&rt, "mc-sim-pool").unwrap();
        near(bar[0], inset, at("the bar"));
        near(bar[0] + bar[2], end, at("the bar's end"));
        near(bar[3], 9., at("the bar's height"));
        let legend = [
            ("About you", "2,140"),
            ("Workspace", "610"),
            ("This project", "5,230"),
            ("Unused", "20"),
        ];
        for (row, (part, tokens)) in legend.into_iter().enumerate() {
            let part_at = drawn_words(&rt, part, side);
            let tokens_at = drawn_words(&rt, tokens, side);
            near(part_at[0], inset + 16., at(part));
            near(
                middle(part_at),
                bar[1] + 31. + 28. * row as f32,
                at(&format!("{part}'s middle")),
            );
            near(tokens_at[0] + tokens_at[2], end, at(tokens));
            near(middle(tokens_at), middle(part_at), at(tokens));
        }
        assert!(
            rt.elements()
                .iter()
                .all(|e| e.key.as_deref() != Some("slot-mc-sim-band-row")),
            "the band is not a row of the list at {window}"
        );
        // The list at its own inset: the heading, then each row under its
        // rule with its place, words, importance and size.
        let heading = drawn_words(&rt, "In its context", list);
        near(heading[0], list[0] + 24., at("the heading"));
        near(middle(heading), y + 37., at("the heading's middle"));
        let row = rect_of(&rt, "mc-sim-row-1").unwrap();
        near(row[0], list[0] + 24., at("row 1"));
        near(row[0] + row[2], list[0] + list[2] - 24., at("row 1's end"));
        near(row[1] - 1., y + 59., at("row 1's rule"));
        let place = drawn_words(&rt, "1", row);
        near(place[0], row[0] + 6., at("row 1's place"));
        near(middle(place), y + 82., at("row 1's place's middle"));
        let said = rt
            .elements()
            .into_iter()
            .find(|e| {
                !e.exiting
                    && e.text
                        .as_deref()
                        .is_some_and(|words| words.starts_with("A resent order"))
            })
            .map(|e| e.rect)
            .expect("row 1's words are drawn");
        near(said[0], row[0] + 32., at("row 1's words"));
        near(
            said[0] + said[2],
            row[0] + row[2] - 88.,
            at("row 1's words' end"),
        );
        let score = drawn_words(&rt, "72", row);
        near(
            score[0] + score[2],
            row[0] + row[2],
            at("row 1's importance"),
        );
        near(middle(score), y + 82., at("row 1's importance's middle"));
        let size = drawn_words(&rt, "43 tokens", row);
        near(size[0] + size[2], row[0] + row[2], at("row 1's size"));
    }
}

/// The field widens for the largest limit Magic Context takes, with its
/// words and unit whole, and the saved limit stands under the field where
/// the side has no room for both on one line, as at the smallest size.
/// Neither ever runs past the side.
#[test]
fn simulator_field_widens_for_the_largest_limit_and_the_saved_limit_wraps_under_it() {
    for (window, width, height) in BODIES {
        let (mut rt, _) = sized_to(width, height, 1.);
        let largest = alfonso_core::model::number(f64::from(u32::MAX));
        let words = largest.clone();
        rt.update(move |s, _| {
            let held = &mut s.data.magic_context.simulator;
            let setting = query(Some(session()), None);
            let mut ranking = held.ranking(&setting).expect("the scene's setting").clone();
            ranking.fit.limit.tokens = u64::from(u32::MAX);
            held.set(setting, Answer::Ranked(Box::new(ranking)));
            s.windows.first_mut().magic.simulator.field = rune::TextEdit::new(words);
        });
        until(&mut rt, |rt| {
            shows_within(rt, &largest, "mc-sim-setting")
                && rect_of(rt, "mc-sim-limit-box").is_some_and(|field| field[2] > 112.)
        });
        let [x, ..] = body(&rt);
        let side = rect_of(&rt, "mc-sim-side").unwrap();
        let (inset, end) = (x + 20., x + side[2] - 20.);
        let field = outer(rect_of(&rt, "mc-sim-limit-box").unwrap());
        let setting = rect_of(&rt, "mc-sim-setting").unwrap();
        let input = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(FIELD))
            .expect("the field is drawn");
        let [shown_w, _] = input.text_size.expect("the field's words are laid out");
        assert!(
            shown_w <= input.rect[2] - input.inset[0] - input.inset[2] + 0.5,
            "the largest limit's {shown_w} points fit the field's {:?} at {window}",
            input.rect
        );
        drawn_words(&rt, "tokens", field);
        let saved = rt
            .elements()
            .into_iter()
            .find(|e| {
                !e.exiting && e.text.as_deref() == Some(largest.as_str()) && inside(e.rect, setting)
            })
            .expect("the saved limit is drawn");
        assert!(!saved.text_cut, "the saved limit is whole at {window}");
        let fits = field[2] + 12. + setting[2] <= end - inset + 0.5;
        println!(
            "{window}: field {field:?}, setting {setting:?}, room {}",
            end - inset
        );
        if fits {
            near(
                setting[0],
                field[0] + field[2] + 12.,
                format!("the saved limit beside the field at {window}"),
            );
            near(
                middle(setting),
                middle(field),
                format!("the saved limit's middle at {window}"),
            );
        } else {
            near(
                setting[0],
                inset,
                format!("the saved limit under the field at {window}"),
            );
            assert!(
                setting[1] >= field[1] + field[3],
                "the saved limit stands under the field at {window}"
            );
        }
        assert!(
            window != 980 || !fits,
            "at the smallest size the saved limit stands under the field"
        );
        assert!(
            field[0] + field[2] <= end + 0.5 && setting[0] + setting[2] <= end + 0.5,
            "the field and the saved limit stay inside the side at {window}"
        );
        let band = rect_of(&rt, "mc-sim-band").unwrap();
        assert!(
            band[1] >= (field[1] + field[3]).max(setting[1] + setting[3]),
            "the band stands under both at {window}"
        );
    }
}

/// Each side scrolls on its own: the wheel over the list moves its rows
/// and leaves the controls where they stand, and the wheel over the left
/// side moves the controls and leaves the rows.
#[test]
fn simulator_sides_scroll_apart() {
    let (_, width, height) = BODIES[0];
    let (mut rt, _) = sized_to(width, height, 1.);
    let top = |rt: &Runtime<App>, key: &str| rect_of(rt, key).map(|rect| rect[1]);
    let (row, who) = (top(&rt, "mc-sim-row-1"), top(&rt, "mc-sim-who"));
    let list = rect_of(&rt, "mc-sim-list").unwrap();
    rt.wheel(list[0] + list[2] / 2., list[1] + list[3] / 2., -60.);
    rt.frame(0.);
    let moved = row.unwrap() - top(&rt, "mc-sim-row-1").unwrap();
    assert!(moved > 30., "the list scrolled by {moved}");
    assert_eq!(top(&rt, "mc-sim-who"), who, "the controls stayed");
    let row = top(&rt, "mc-sim-row-1");
    let side = rect_of(&rt, "mc-sim-side").unwrap();
    rt.wheel(side[0] + side[2] / 2., side[1] + side[3] / 2., -60.);
    rt.frame(0.);
    let moved = who.unwrap() - top(&rt, "mc-sim-who").unwrap();
    assert!(moved > 30., "the left side scrolled by {moved}");
    assert_eq!(top(&rt, "mc-sim-row-1"), row, "the rows stayed");

    // When the user comes back from the header, Tab must reveal Seen by
    // without disturbing the independently scrolled ranking.
    rt.update(|_, tx| tx.focus("mc-tab-Dreamer", true));
    until(&mut rt, |rt| focus(rt).as_deref() == Some("mc-tab-Dreamer"));
    key(&mut rt, Key::Tab);
    until(&mut rt, |rt| {
        focus(rt).as_deref() == Some("mc-sim-who")
            && rect_of(rt, "mc-sim-who").is_some_and(|control| inside(control, side))
    });
    assert_eq!(top(&rt, "mc-sim-row-1"), row);
}

/// One box `crates/design-check` compares, from the body's corner; words are marked
/// so the check samples their ink.
fn frame_box(id: &str, [x, y, w, h]: [f32; 4], body: [f32; 4], words: bool) -> Value {
    serde_json::json!({
        "id": id, "x": x - body[0], "y": y - body[1], "w": w, "h": h, "text": words,
    })
}

/// How far right the ink in `rect` reaches, from the picture: a line of
/// words may be given a box wider than its last letter.
fn ink_end(pixels: &[u8], stride: usize, scale: f32, [x, y, w, h]: [f32; 4]) -> f32 {
    let px = |at: f32| (at * scale).round() as usize;
    let colour = |col: usize, row: usize| {
        let at = (row * stride + col) * 4;
        [pixels[at], pixels[at + 1], pixels[at + 2]]
    };
    let ground = colour(px(x), px(y));
    let mut end = px(x);
    for row in px(y)..px(y + h) {
        for col in px(x)..px(x + w) {
            if colour(col, row)
                .iter()
                .zip(ground)
                .any(|(a, b)| a.abs_diff(b) > 48)
            {
                end = end.max(col + 1);
            }
        }
    }
    end as f32 / scale
}

/// Pictures of the tab's body at three window sizes, with the boxes
/// `crates/design-check` compares with reference pictures, which aren't in this
/// repository. `SIMULATOR_CAPTURE` names a folder; each size is written to
/// `simulator/<window width>.png` and `.json` under it, at twice as many pixels as
/// points.
#[test]
#[ignore = "writes PNGs and needs an off-screen GPU"]
fn capture_simulator_bodies() {
    use rune::render::write_png;

    const SCALE: f32 = 2.;
    let folder =
        PathBuf::from(std::env::var_os("SIMULATOR_CAPTURE").expect("set SIMULATOR_CAPTURE"))
            .join("simulator");
    std::fs::create_dir_all(&folder).unwrap();
    for (window, width, height) in BODIES {
        let (mut rt, (window_w, window_h)) = sized_to(width, height, SCALE);
        let (pixels_w, pixels_h) = (
            (window_w * SCALE).round() as u32,
            (window_h * SCALE).round() as u32,
        );
        let pixels = crate::screen_tests::gpu::Pictures::sized(pixels_w, pixels_h).capture(&mut rt);
        let stride = pixels_w as usize;
        let body = body(&rt);
        let (left, top) = (
            (body[0] * SCALE).round() as usize,
            (body[1] * SCALE).round() as usize,
        );
        let (crop_w, crop_h) = (
            (width * SCALE).round() as usize,
            (height * SCALE).round() as usize,
        );
        let mut crop = Vec::with_capacity(crop_w * crop_h * 4);
        for row in top..top + crop_h {
            let start = (row * stride + left) * 4;
            crop.extend_from_slice(&pixels[start..start + crop_w * 4]);
        }
        write_png(
            &folder.join(format!("{window}.png")),
            crop_w as u32,
            crop_h as u32,
            &crop,
        )
        .unwrap();
        let words = |text: &str, within: [f32; 4]| {
            let [x, y, _, h] = drawn_words(&rt, text, within);
            let end = ink_end(&pixels, stride, SCALE, drawn_words(&rt, text, within));
            [x, y, end - x, h]
        };
        let side = rect_of(&rt, "mc-sim-side").unwrap();
        let list = rect_of(&rt, "mc-sim-list").unwrap();
        let row = rect_of(&rt, "mc-sim-row-1").unwrap();
        let score_bar = rt
            .elements()
            .into_iter()
            .find(|e: &ElementInfo| {
                !e.exiting
                    && (e.rect[2] - 40.).abs() < 0.1
                    && (e.rect[3] - 4.).abs() < 0.1
                    && inside(e.rect, row)
            })
            .map(|e| e.rect)
            .expect("row 1's importance bar");
        // The headline's first line: its box, one line of its type high.
        let head = {
            let [x, y, w, h] = rect_of(&rt, "mc-sim-band-head").expect("the headline");
            [x, y, w, h.min(15. * crate::ui::scale::LINE_HEIGHT)]
        };
        let head_end = ink_end(&pixels, stride, SCALE, head);
        let mut boxes = vec![
            frame_box("side", side, body, false),
            frame_box("list", list, body, false),
            frame_box("seen-by", words("Seen by", side), body, true),
            frame_box(
                "who",
                outer(rect_of(&rt, "mc-sim-who").unwrap()),
                body,
                false,
            ),
            frame_box("limit", words("Limit", side), body, true),
            frame_box(
                "field",
                outer(rect_of(&rt, "mc-sim-limit-box").unwrap()),
                body,
                false,
            ),
            frame_box("setting", words("Setting", side), body, true),
            frame_box(
                "band-head",
                [head[0], head[1], head_end - head[0], head[3]],
                body,
                true,
            ),
            frame_box("bar", rect_of(&rt, "mc-sim-pool").unwrap(), body, false),
        ];
        for (id, part, tokens) in [
            ("about-you", "About you", "2,140"),
            ("workspace", "Workspace", "610"),
            ("this-project", "This project", "5,230"),
            ("unused", "Unused", "20"),
        ] {
            boxes.push(frame_box(
                &format!("legend-{id}"),
                words(part, side),
                body,
                true,
            ));
            boxes.push(frame_box(
                &format!("legend-{id}-tokens"),
                words(tokens, side),
                body,
                true,
            ));
        }
        boxes.extend([
            frame_box("heading", words("In its context", list), body, true),
            frame_box("heading-count", words("31", list), body, true),
            frame_box(
                "row-1",
                [row[0], row[1] - 1., row[2], row[3] + 1.],
                body,
                false,
            ),
            frame_box("row-1-place", words("1", row), body, true),
            frame_box("row-1-score-bar", score_bar, body, false),
            frame_box("row-1-tokens", words("43 tokens", row), body, true),
        ]);
        let frame = serde_json::json!({
            "board": "simulator", "state": window.to_string(), "width": width,
            "height": height, "scale": SCALE, "boxes": boxes,
        });
        std::fs::write(
            folder.join(format!("{window}.json")),
            serde_json::to_vec_pretty(&frame).unwrap(),
        )
        .unwrap();
    }
}
