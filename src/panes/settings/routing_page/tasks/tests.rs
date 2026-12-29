//! Window tests of the Tasks tab over the draft samples, some with a member
//! changed: what it draws, and the whole request each control makes. Nothing
//! is sent: the test reads each request and gives the reply.

use alfonso_core::wire::routing_page::Failure;
use rune::accesskit::{Action, ActionData};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::super::tests::{
    answer, asked, click_on, draws, fail, holds, in_window, pane, part, push, read, says, sent,
    show_tab, stage, unread, works,
};
use super::super::{shown, task_page};
use super::cards::shows_part;
use super::slider::{SLIDER, THUMB, THUMB_SIZE};
use super::*;
use crate::panes::settings::{scroll, views};
use crate::screen_tests::settle;
use crate::source::routing_page::tests::saves::settings_read;
use crate::source::routing_page::tests::{
    self as wire, DELEGATED, PAGE, PAGE_CHANGE, SUMMARY, sample,
};
use crate::state::FIRST;

const WITHDRAWN: &str =
    include_str!("../../../../../fixtures/route-settings-draft-3/page-withdrawn.reply.json");
const RESEARCH: &str = "prefrontal.athena";
const OPUS: &str = "anthropic/claude-opus-5-6";
const ASTRA: &str = "openai/gpt-6.3-astra";
/// The scale's limits in the samples.
const MIN: f32 = 1500.;
const MAX: f32 = 2300.;

/// The first window on the tab, which shows `page`.
fn showing(page: &Value) -> Runtime<App> {
    let mut rt = unread();
    answer(&mut rt, page);
    rt.update(|s, _| settings_read(s));
    settle(&mut rt, 3);
    rt
}

/// The sample page after `change`.
fn built(change: impl FnOnce(&mut Value)) -> Value {
    let mut page = sample(PAGE);
    change(&mut page);
    page
}

fn task<'a>(page: &'a mut Value, id: &str) -> &'a mut Value {
    let tasks = page["tasks"].as_array_mut().unwrap();
    tasks.iter_mut().find(|task| task["id"] == id).unwrap()
}

/// The sample's draft with 100 at `score`.
fn at_score(score: u32) -> Value {
    wire::with(PAGE_CHANGE, "/quality_scale/top_score/value", json!(score))
}

/// The whole body that asks for the scale at `score` on the page `on`.
fn asks_for(on: &Value, score: Value) -> Value {
    json!({
        "base": on["base"], "edits": on["edits"],
        "change": {"kind": "quality_scale", "top_score": score}
    })
}

/// The one request there is, answered with `reply`.
#[track_caller]
fn answered(rt: &mut Runtime<App>, reply: &Value) -> Value {
    let mut query = Value::Null;
    rt.update(|s, _| {
        let (id, asked) = wire::page_asked(sent(s));
        wire::answer_page(s, id, reply);
        query = asked;
    });
    settle(rt, 3);
    query
}

#[track_caller]
fn element(rt: &Runtime<App>, name: &str) -> ElementInfo {
    let key = part(rt, name);
    let mut found = rt.elements().into_iter();
    found
        .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
        .unwrap_or_else(|| panic!("{name} isn't drawn"))
}

/// The words drawn inside `name`, from the top and the left.
#[track_caller]
fn words_in(rt: &Runtime<App>, name: &str) -> Vec<String> {
    let [x, y, w, h] = element(rt, name).rect;
    let mut found: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let [left, top, width, height] = e.rect;
            let inside = left >= x - 0.5
                && top >= y - 0.5
                && left + width <= x + w + 0.5
                && top + height <= y + h + 0.5;
            Some((top, left, e.text.filter(|_| inside)?))
        })
        .collect();
    found.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap());
    found.into_iter().map(|(_, _, words)| words).collect()
}

/// What a screen reader says of `name`: its label and its value.
#[track_caller]
fn spoken(rt: &Runtime<App>, name: &str) -> (Option<String>, Option<String>) {
    let key = part(rt, name);
    let tree = rt.accessibility_tree();
    let mut nodes = tree.nodes.iter();
    let (_, node) = nodes
        .find(|(_, node)| node.author_id() == Some(key.as_str()))
        .unwrap_or_else(|| panic!("{name} isn't spoken"));
    (
        node.label().map(str::to_owned),
        node.value().map(str::to_owned),
    )
}

/// Where the pointer is on the slider at `score`.
#[track_caller]
fn at(rt: &Runtime<App>, score: f32) -> (f32, f32) {
    let [x, y, w, h] = element(rt, SLIDER).rect;
    let along = (score - MIN) / (MAX - MIN);
    (x + THUMB_SIZE / 2. + along * (w - THUMB_SIZE), y + h / 2.)
}

/// The score under the thumb's middle.
#[track_caller]
fn thumb_at(rt: &Runtime<App>) -> f32 {
    let [x, _, w, _] = element(rt, SLIDER).rect;
    let thumb = element(rt, THUMB).rect;
    MIN + (thumb[0] - x) / (w - THUMB_SIZE) * (MAX - MIN)
}

fn down(rt: &mut Runtime<App>, score: f32) {
    let (x, y) = at(rt, score);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(rt, 3);
}

fn drag(rt: &mut Runtime<App>, score: f32) {
    let (x, y) = at(rt, score);
    rt.pointer_move(x, y);
    settle(rt, 3);
}

fn up(rt: &mut Runtime<App>, score: f32) {
    let (x, y) = at(rt, score);
    rt.pointer_up(x, y);
    settle(rt, 3);
}

fn focus(rt: &mut Runtime<App>, name: &str) {
    let key = part(rt, name);
    rt.update(move |_, tx| tx.focus(key, true));
    settle(rt, 3);
}

fn push_shift(rt: &mut Runtime<App>, key: Key) {
    let mods = Mods {
        shift: true,
        ..Mods::default()
    };
    rt.key(KeyEvent { key, mods });
    settle(rt, 3);
}

/// Brings `name` into sight and presses it.
#[track_caller]
fn press(rt: &mut Runtime<App>, name: &str) {
    let key = part(rt, name);
    let (page, at) = (scroll(pane(rt, FIRST), "page"), key.clone());
    rt.update(move |_, tx| tx.scroll_into_view_in(page, at));
    settle(rt, 3);
    click_on(rt, &key);
}

/* What stands on the tab. */

#[test]
fn the_tab_shows_the_scale_the_notices_and_every_task_as_served() {
    let rt = read();
    for said in [
        "How good is 100?",
        "Every job has a difficulty from 0 to 100. This sets which model quality counts as 100.",
        "Follow the strongest model",
        "Saves quota",
        "Strongest model more often",
        "100 means as good as Claude Opus 5.6",
        "(score 2300)",
        "This moves by itself when a stronger model arrives, and every level then needs a better \
         model.",
        "Your last 852 delegated jobs would go to",
        "40% of delegated jobs depend on one sign-in.",
        "Who does what",
        "Simulate a job",
    ] {
        assert!(says(&rt, said), "{said}");
    }
    assert!(!says(&rt, "Quick setup"), "this version has none");
    let ids = [
        "head",
        "example.untitled",
        DELEGATED,
        "prefrontal.sidekick",
        RESEARCH,
        SUMMARY,
    ];
    let cards: Vec<_> = ids
        .iter()
        .map(|id| element(&rt, &task_part(id)).rect)
        .collect();
    assert!(
        cards
            .windows(2)
            .all(|two| two[0][1] + two[0][3] < two[1][1]),
        "the cards stand in the served order"
    );
    let shown = ids.map(|id| words_in(&rt, &shows_part(id)));
    assert_eq!(shown[0], ["Choose a model in each chat."]);
    assert_eq!(shown[1], ["No recent jobs"]);
    assert_eq!(
        shown[2],
        [
            "GPT-6.2 Sol (OpenAI) 55%",
            "Claude Opus 5.6 40%",
            "GPT-6.1 Terra 4.5%"
        ]
    );
    assert_eq!(shown[3], ["No recent jobs"]);
    assert_eq!(shown[4], ["Claude Opus 5.6", "GPT-6.3 Astra", "Empty seat"]);
    assert_eq!(
        shown[5],
        [
            "1.",
            "Claude Sonnet 5.5",
            "· No sign-in",
            "2.",
            "GPT-6.2 Sol (OpenAI)",
            "3.",
            "example/retired-model",
            "· Retired"
        ]
    );
    let (label, _) = spoken(&rt, &task_part(RESEARCH));
    assert_eq!(
        label.as_deref(),
        Some("Research, Automatic, Claude Opus 5.6, GPT-6.3 Astra, Empty seat")
    );
    let bar = part(&rt, "bar");
    assert!(!draws(&rt, &bar), "nothing waits to be saved");
}

/// Without a list of models there are no scores, picks or shares, and
/// nothing stands for them.
#[test]
fn a_withdrawn_list_of_models_leaves_out_scores_and_shares() {
    let mut rt = showing(&sample(WITHDRAWN));
    assert!(says(&rt, words::CATALOG_WITHDRAWN));
    for gone in [scale::FOLLOW, scale::TRACK, SLIDER, scale::JOBS, "notice-0"] {
        assert!(!draws(&rt, &part(&rt, gone)), "{gone}");
    }
    let elements = rt.elements();
    let mut texts = elements.iter().filter_map(|e| e.text.as_deref());
    assert!(!texts.any(|text| text.contains('%') || text.contains("100 means")));
    assert_eq!(words_in(&rt, &shows_part(DELEGATED)), ["\u{2014}"]);
    let (label, _) = spoken(&rt, &task_part(DELEGATED));
    assert_eq!(
        label.as_deref(),
        Some("Delegated work, Automatic, Not known")
    );
    assert_eq!(words_in(&rt, &shows_part(RESEARCH)), ["Empty seat"; 3]);
    // The tasks still open.
    press(&mut rt, &task_part(DELEGATED));
    assert!(says(&rt, words::ALL_TASKS));
}

#[test]
fn a_task_whose_jobs_are_all_refused_shows_no_model() {
    let page = built(|page| {
        let task = task(page, DELEGATED);
        task["mix"] = json!([]);
        task["refused"] = json!({"jobs": 852, "percent": 100.0});
    });
    let rt = showing(&page);
    assert_eq!(words_in(&rt, &shows_part(DELEGATED)), ["No model 100%"]);
    assert_eq!(
        words_in(&rt, scale::JOBS),
        [
            "Your last 852 delegated jobs would go to",
            "No model",
            "100%",
            "· 852 jobs"
        ]
    );
}

/// Counts that routing doesn't give are unknown. Only a served total of
/// none says that there were no jobs.
#[test]
fn unknown_counts_are_not_no_jobs() {
    let page = built(|page| {
        let task = task(page, "prefrontal.sidekick");
        task["jobs"] = Value::Null;
        task["description"] = json!("Fonsos’ quick questions");
    });
    let rt = showing(&page);
    assert_eq!(
        words_in(&rt, &shows_part("prefrontal.sidekick")),
        ["\u{2014}"]
    );
    assert_eq!(
        words_in(&rt, &shows_part("example.untitled")),
        ["No recent jobs"]
    );
    assert!(says(&rt, "Fonsos’ quick questions"));
}

/// Every mark's line stands at its score, and no words touch other words, a
/// line, or the card's edge.
#[test]
fn each_mark_stands_at_its_score_clear_of_the_others() {
    let overlap = |a: [f32; 4], b: [f32; 4]| {
        a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
    };
    let page = sample(PAGE);
    let marks = page["quality_scale"]["marks"].as_array().unwrap();
    for size in [(1280., 800.), (980., 640.)] {
        let mut rt = read();
        rt.set_viewport(size, 1.);
        settle(&mut rt, 3);
        let card = element(&rt, "scale").rect;
        let drawn: Vec<_> = marks
            .iter()
            .enumerate()
            .map(|(place, mark)| {
                let words = element(&rt, &scale::mark_part(mark["model"].as_str().unwrap()));
                let line = element(&rt, &format!("mark-line-{place}")).rect;
                let (x, _) = at(&rt, mark["score"].as_f64().unwrap() as f32);
                assert!((line[0] + line[2] / 2. - x).abs() < 0.6, "{size:?} {mark}");
                let words = words.rect;
                assert!(words[0] >= card[0] && words[0] + words[2] <= card[0] + card[2]);
                (words, line)
            })
            .collect();
        for (at, (words, line)) in drawn.iter().enumerate() {
            for (other, other_line) in &drawn[at + 1..] {
                assert!(!overlap(*words, *other), "{size:?}");
                assert!(
                    !overlap(*words, *other_line) && !overlap(*other, *line),
                    "{size:?}"
                );
            }
        }
        assert!((thumb_at(&rt) - MAX).abs() < 1.);
    }
}

/// On a narrow page who does the work stands under the task's name, and
/// long words push nothing out of the card.
#[test]
fn a_narrow_page_stacks_each_card_and_long_words_stay_inside() {
    let long = "A model whose name goes on for much longer than any card on this page is wide, so \
                that it has to give way to what stands beside it";
    let page = built(|page| {
        for id in [DELEGATED, SUMMARY, RESEARCH] {
            let task = task(page, id);
            task["title"] = json!(long);
            task["description"] = json!(long);
        }
        for model in page["models"].as_array_mut().unwrap() {
            if model["id"] == OPUS {
                model["name"] = json!(long);
            }
        }
    });
    for size in [(1280., 800.), (980., 640.)] {
        let mut rt = showing(&page);
        rt.set_viewport(size, 1.);
        settle(&mut rt, 3);
        for id in [DELEGATED, SUMMARY, RESEARCH] {
            let card = element(&rt, &task_part(id));
            let shows = element(&rt, &shows_part(id)).rect;
            let [x, y, w, h] = card.rect;
            let inside = format!("{}/", card.path);
            for e in rt.elements() {
                if !e.exiting && e.path.starts_with(&inside) {
                    assert!(e.rect[0] >= x - 0.5, "{size:?} {id} {:?}", e.text);
                    assert!(
                        e.rect[0] + e.rect[2] <= x + w + 0.5,
                        "{size:?} {id} {:?}",
                        e.text
                    );
                }
            }
            let stacked = shows[0] < x + 40.;
            assert_eq!(stacked, size.0 < 1000., "{size:?} {id}");
            assert!(shows[1] + shows[3] <= y + h);
        }
    }
}

/* The scale's controls. */

#[test]
fn the_pointer_takes_a_near_marks_score_and_any_other_exactly() {
    let page = sample(PAGE);
    // GPT-6.3 Astra is marked at 2198.
    for (pointed, score) in [(2193.4, 2198), (2203., 2198), (2190., 2190), (2060., 2060)] {
        let mut rt = read();
        down(&mut rt, pointed);
        assert_eq!(
            answered(&mut rt, &at_score(score)),
            asks_for(&page, json!(score))
        );
        up(&mut rt, pointed);
        assert_eq!(asked(&mut rt), Vec::<Value>::new(), "it has that already");
        assert!((thumb_at(&rt) - score as f32).abs() < 1.);
    }
}

/// While one value is out the thumb follows the pointer, and only the last
/// value goes next.
#[test]
fn a_drag_sends_one_value_at_a_time_and_settles_the_last() {
    let page = sample(PAGE);
    let mut rt = read();
    down(&mut rt, 2100.);
    for score in [2080., 2050., 1900.] {
        drag(&mut rt, score);
        assert!((thumb_at(&rt) - score).abs() < 1.5, "{score}");
    }
    assert!(says(&rt, "100 means a score of 1900"));
    assert_eq!(
        answered(&mut rt, &at_score(2100)),
        asks_for(&page, json!(2100))
    );
    assert!(
        (thumb_at(&rt) - 1900.).abs() < 1.5,
        "the reply doesn't move it"
    );
    up(&mut rt, 1850.);
    assert_eq!(
        answered(&mut rt, &at_score(1900)),
        asks_for(&at_score(2100), json!(1900))
    );
    assert_eq!(
        answered(&mut rt, &at_score(1850)),
        asks_for(&at_score(1900), json!(1850))
    );
    assert!(says(&rt, "100 means a score of 1850"));
}

/// A click on the thumb keeps 100 following the strongest model, and one
/// that starts off its middle doesn't move it.
#[test]
fn a_press_on_the_thumb_moves_nothing_by_itself() {
    let mut rt = read();
    down(&mut rt, 2292.);
    up(&mut rt, 2292.);
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    assert!(!holds(&rt));

    down(&mut rt, 2292.);
    drag(&mut rt, 2242.);
    assert!((thumb_at(&rt) - 2250.).abs() < 1.5);
    up(&mut rt, 2242.);
    let page = sample(PAGE);
    assert_eq!(
        answered(&mut rt, &at_score(2250)),
        asks_for(&page, json!(2250))
    );
}

/// Escape takes back what the drag did, also what already went out: 100
/// follows the strongest model again.
#[test]
fn escape_gives_the_drag_up() {
    let page = sample(PAGE);
    let mut rt = read();
    down(&mut rt, 2100.);
    drag(&mut rt, 2000.);
    rt.key(KeyEvent::from(Key::Escape));
    settle(&mut rt, 3);
    up(&mut rt, 2000.);
    assert_eq!(
        answered(&mut rt, &at_score(2100)),
        asks_for(&page, json!(2100))
    );
    assert_eq!(
        answered(&mut rt, &page),
        json!({"base": page["base"], "edits": []})
    );
    assert!(says(&rt, "100 means as good as Claude Opus 5.6"));
    assert!(!holds(&rt));
}

/// The slider goes with the tab. A drag under way must end then, or it
/// would hold back every later press.
#[test]
fn a_drag_ends_when_the_window_leaves_the_tab() {
    let mut rt = read();
    down(&mut rt, 2100.);
    in_window(&mut rt, FIRST, |s, tx| {
        let pane = crate::panes::settings::settings_pane(s, FIRST).unwrap();
        go_to_task(s, pane, SUMMARY, tx);
    });
    assert_eq!(views(&rt.state, FIRST).routing_page.tasks.drag, None);
    let page = sample(PAGE);
    assert_eq!(
        answered(&mut rt, &at_score(2100)),
        asks_for(&page, json!(2100))
    );
    let undone = json!({"base": page["base"], "edits": []});
    assert_eq!(answered(&mut rt, &page), undone);
    assert!(!holds(&rt));
}

/// A request that fails while the pointer is down turns the controls off.
/// The release still counts, so trying again keeps the value.
#[test]
fn a_failure_during_a_drag_doesnt_take_it_back() {
    let page = sample(PAGE);
    let mut rt = read();
    down(&mut rt, 2100.);
    fail(&mut rt, Failure::Unreachable);
    up(&mut rt, 2100.);
    assert!((thumb_at(&rt) - 2100.).abs() < 1.5);
    assert!(!works(&rt, &part(&rt, SLIDER)));
    let again = part(&rt, "again");
    click_on(&mut rt, &again);
    assert_eq!(
        answered(&mut rt, &at_score(2100)),
        asks_for(&page, json!(2100))
    );
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    assert!(says(&rt, "100 means a score of 2100"));
}

/// Keys set the exact score, so they step off a mark both ways, and past
/// scores the pointer would leave for a mark.
#[test]
fn keys_set_the_exact_score_and_step_off_a_mark_both_ways() {
    let mut rt = showing(&at_score(2198));
    focus(&mut rt, SLIDER);
    let mut on = 2198;
    let mut step = |rt: &mut Runtime<App>, press: &dyn Fn(&mut Runtime<App>), to: u32| {
        press(rt);
        let query = answered(rt, &at_score(to));
        assert_eq!(query, asks_for(&at_score(on), json!(to)));
        on = to;
    };
    let plain = |key: Key| move |rt: &mut Runtime<App>| push(rt, key.clone());
    let shift = |key: Key| move |rt: &mut Runtime<App>| push_shift(rt, key.clone());
    step(&mut rt, &plain(Key::Left), 2197);
    step(&mut rt, &plain(Key::Up), 2198);
    step(&mut rt, &plain(Key::Right), 2199);
    step(&mut rt, &plain(Key::Down), 2198);
    step(&mut rt, &shift(Key::Left), 2188);
    step(&mut rt, &shift(Key::Right), 2198);
    step(&mut rt, &shift(Key::Up), 2208);
    step(&mut rt, &shift(Key::Down), 2198);
    step(&mut rt, &plain(Key::Home), 1500);
    step(&mut rt, &plain(Key::End), 2300);
    // At the end there is nothing further to ask for.
    push(&mut rt, Key::Right);
    push_shift(&mut rt, Key::Right);
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    assert!(element(&rt, SLIDER).focused, "it keeps the keyboard");
}

/// A held key goes on from the last score asked for, and only the newest
/// one waits behind the request that is out.
#[test]
fn keys_go_on_while_an_answer_is_out() {
    let mut rt = showing(&at_score(2198));
    focus(&mut rt, SLIDER);
    for _ in 0..4 {
        push(&mut rt, Key::Left);
    }
    assert!(says(&rt, "100 means a score of 2194"));
    assert_eq!(
        answered(&mut rt, &at_score(2197)),
        asks_for(&at_score(2198), json!(2197))
    );
    assert_eq!(
        answered(&mut rt, &at_score(2194)),
        asks_for(&at_score(2197), json!(2194))
    );
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
}

#[test]
fn a_screen_reader_reads_and_sets_the_exact_score() {
    let page = sample(PAGE);
    let mut rt = read();
    let said = |rt: &Runtime<App>| spoken(rt, SLIDER);
    let label = Some(words::SCALE_SPOKEN.to_owned());
    assert_eq!(
        said(&rt),
        (
            label.clone(),
            Some("Claude Opus 5.6, score 2300".to_owned())
        )
    );
    let slider = part(&rt, SLIDER);
    // Two away from a mark, where the pointer would take the mark's score.
    let value = Some(ActionData::NumericValue(2196.));
    assert!(rt.accessibility_action(&slider, Action::SetValue, value));
    settle(&mut rt, 3);
    assert_eq!(
        answered(&mut rt, &at_score(2196)),
        asks_for(&page, json!(2196))
    );
    assert_eq!(said(&rt), (label, Some("2196".to_owned())));
    for (action, from, to) in [
        (Action::Increment, 2196, 2197),
        (Action::Decrement, 2197, 2196),
    ] {
        assert!(rt.accessibility_action(&slider, action, None));
        settle(&mut rt, 3);
        assert_eq!(
            answered(&mut rt, &at_score(to)),
            asks_for(&at_score(from), json!(to))
        );
    }
}

#[test]
fn the_switch_sends_the_score_shown_or_null() {
    let page = sample(PAGE);
    let mut rt = read();
    press(&mut rt, scale::FOLLOW);
    let set = at_score(2300);
    assert_eq!(answered(&mut rt, &set), asks_for(&page, json!(2300)));
    press(&mut rt, scale::FOLLOW);
    // It follows at once, before the answer.
    assert!(says(&rt, words::SCALE_MOVES));
    assert_eq!(answered(&mut rt, &page), asks_for(&set, Value::Null));

    let mut rt = showing(&at_score(2189));
    assert!(says(&rt, words::SCALE_STAYS));
    press(&mut rt, scale::FOLLOW);
    assert!(says(&rt, "100 means as good as Claude Opus 5.6"));
    assert_eq!(asked(&mut rt), [asks_for(&at_score(2189), Value::Null)]);
}

#[test]
fn a_mark_is_a_button_for_its_score() {
    let page = sample(PAGE);
    let mut rt = read();
    let astra = scale::mark_part(ASTRA);
    assert_eq!(
        spoken(&rt, &astra).0.as_deref(),
        Some("GPT-6.3 Astra, score 2198")
    );
    press(&mut rt, &astra);
    let on = at_score(2198);
    assert_eq!(answered(&mut rt, &on), asks_for(&page, json!(2198)));
    assert!(says(&rt, "100 means as good as GPT-6.3 Astra"));
    press(&mut rt, &astra);
    assert_eq!(asked(&mut rt), Vec::<Value>::new(), "100 stands there");
    focus(&mut rt, &scale::mark_part(OPUS));
    push(&mut rt, Key::Enter);
    assert_eq!(asked(&mut rt), [asks_for(&on, json!(2300))]);
}

/// What was asked for shows at once while everything else stays, and a
/// refusal brings the old value back with its reason.
#[test]
fn a_refused_score_goes_back_and_says_why() {
    let mut rt = read();
    let settled = element(&rt, THUMB).border_color;
    press(&mut rt, &scale::mark_part(ASTRA));
    assert!(says(&rt, "100 means as good as GPT-6.3 Astra"));
    assert_ne!(element(&rt, THUMB).border_color, settled, "it is pending");
    assert!(says(&rt, "40% of delegated jobs depend on one sign-in."));
    fail(&mut rt, Failure::InvalidChange(None));
    assert!(says(&rt, "100 means as good as Claude Opus 5.6"));
    assert_eq!(element(&rt, THUMB).border_color, settled);
    assert_eq!(words_in(&rt, scale::REFUSED), ["That isn’t possible here."]);
    press(&mut rt, &scale::mark_part(ASTRA));
    assert!(!draws(&rt, &part(&rt, scale::REFUSED)));
}

/// A setting that is locked says why and takes nothing, wherever it is
/// offered. What stands beside it still works.
#[test]
fn a_locked_scale_says_why_and_leaves_the_rest_alone() {
    let mut page = at_score(2189);
    page["quality_scale"]["top_score"]["locked"] = json!("set_for_all_computers");
    page["notices"] = sample(PAGE)["notices"].clone();
    let mut rt = showing(&page);
    assert_eq!(
        words_in(&rt, scale::LOCKED),
        ["Set for all your computers."]
    );
    let slider = part(&rt, SLIDER);
    let controls = [
        SLIDER.to_owned(),
        scale::FOLLOW.to_owned(),
        scale::mark_part(ASTRA),
        offer_part(0),
    ];
    for name in &controls {
        assert!(!works(&rt, &part(&rt, name)), "{name}");
        press(&mut rt, name);
        focus(&mut rt, name);
        push(&mut rt, Key::Left);
        push(&mut rt, Key::Enter);
    }
    down(&mut rt, 1700.);
    drag(&mut rt, 1800.);
    up(&mut rt, 1800.);
    let value = Some(ActionData::NumericValue(1700.));
    rt.accessibility_action(&slider, Action::SetValue, value);
    settle(&mut rt, 3);
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    assert!((thumb_at(&rt) - 2189.).abs() < 1.);

    press(&mut rt, &open_part(0));
    assert!(
        says(&rt, words::ALL_TASKS),
        "the notice's other button works"
    );
}

/// While the Advanced tab holds a change, no control here takes a press.
#[test]
fn a_change_in_advanced_turns_the_scale_off() {
    let mut rt = read();
    let slider = part(&rt, SLIDER);
    assert!(works(&rt, &slider));
    show_tab(&mut rt, Tab::Advanced);
    assert!(stage(&mut rt, FIRST, "/accounts/strategy", json!("sticky")));
    show_tab(&mut rt, Tab::Tasks);
    assert!(!works(&rt, &slider));
    assert!(!works(&rt, &part(&rt, &offer_part(0))));
    assert!(works(&rt, &part(&rt, &task_part(DELEGATED))));
}

/* The notices and the way on from here. */

/// Notices in the served order, each with its own buttons. An offer names
/// the model that has the score where exactly one is marked at it.
#[test]
fn notices_stand_as_served_and_an_offer_goes_back_as_it_came() {
    let offer = |score: u32| {
        json!({"change": {"kind": "quality_scale", "top_score": score, "newer": [1, null]},
               "percent_after": 3.3})
    };
    let notice = |code: &str, suggestion: Value| {
        json!({"code": code, "task": DELEGATED, "from_iq": 75, "jobs": 344, "percent": 40.4,
               "account": null, "suggestion": suggestion})
    };
    let page = built(|page| {
        let marks = page["quality_scale"]["marks"].as_array_mut().unwrap();
        // Two models at one score.
        marks.push(json!({"model": "xai/grok-4.7", "score": 1970}));
        page["notices"] = json!([
            notice("no_model_left", offer(2198)),
            notice("one_account_left", offer(1970)),
            notice("one_account_left", offer(2189)),
            notice("later", Value::Null)
        ]);
    });
    let mut rt = showing(&page);
    // High enough that no notice stands under the hints at the window's foot.
    rt.set_viewport((1280., 1000.), 1.);
    settle(&mut rt, 3);
    let boxes: Vec<_> = (0..4)
        .map(|at| element(&rt, &format!("notice-{at}")).rect)
        .collect();
    assert!(
        boxes
            .windows(2)
            .all(|two| two[0][1] + two[0][3] < two[1][1])
    );
    let sorted = |at: usize| {
        let mut words = words_in(&rt, &format!("notice-{at}"));
        words.sort();
        words
    };
    assert_eq!(
        sorted(0),
        [
            "40% of delegated jobs have no model.",
            "Choose models",
            "No allowed model is good enough and has quota. Jobs that only lack quota wait until \
             there is some again. The others stop and say why.",
            "Set 100 to GPT-6.3 Astra"
        ]
    );
    let one = "Delegated work: jobs from difficulty 75 up depend on one sign-in.";
    assert_eq!(sorted(1), ["Allow another model", one, "Set 100 to 1970"]);
    assert_eq!(sorted(2), ["Allow another model", one, "Set 100 to 2189"]);
    assert_eq!(sorted(3), ["Something here needs a look."]);

    press(&mut rt, &offer_part(1));
    let query = answered(&mut rt, &at_score(1970));
    assert_eq!(
        query,
        json!({"base": page["base"], "edits": [], "change": offer(1970)["change"]})
    );
}

#[test]
fn a_card_and_a_notice_open_the_tasks_page_by_pointer_and_by_key() {
    let mut rt = read();
    let opened = |rt: &Runtime<App>| views(&rt.state, FIRST).routing.task.clone();
    let all = |rt: &mut Runtime<App>| {
        let back = part(rt, task_page::ALL_TASKS);
        click_on(rt, &back);
        assert_eq!(opened(rt), None);
    };
    press(&mut rt, &task_part(SUMMARY));
    assert_eq!(opened(&rt).as_deref(), Some(SUMMARY));
    all(&mut rt);
    focus(&mut rt, &task_part(RESEARCH));
    push(&mut rt, Key::Enter);
    assert_eq!(opened(&rt).as_deref(), Some(RESEARCH));
    all(&mut rt);
    press(&mut rt, &open_part(0));
    assert_eq!(opened(&rt).as_deref(), Some(DELEGATED));
    all(&mut rt);
    press(&mut rt, SIMULATE);
    assert_eq!(shown(&rt.state, FIRST), Some(Tab::Simulation));
    let changes = asked(&mut rt)
        .iter()
        .filter(|query| query.get("change").is_some())
        .count();
    assert_eq!(changes, 0);
}
