//! Magic Context's summarizer in the message box: a mark and a few words
//! after the model in the box's bottom row, cut before the model's name in
//! a narrow box, with the whole sentence as their spoken label and tooltip.

use rune::Runtime;
use rune::runtime::ElementInfo;

use super::{SUMMARIZER_KEY, SUMMARIZER_MARK_KEY, SUMMARIZER_WORDS_KEY};
use crate::screen_tests::{rect_of, settle, window_of};
use crate::state::App;
use crate::ui::scale::S8;

/// A window on `scene`, one of the summarizer's pictures, once its words
/// and the model stand in the message box.
fn summarizing(scene: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(name, _)| *name == scene)
        .unwrap_or_else(|| panic!("no scene {scene}"))
        .1;
    rt.update(|s, _| show(s));
    wait(&mut rt, "the summarizer's words and the model", |rt| {
        element(rt, SUMMARIZER_WORDS_KEY).is_some() && element(rt, "model-words").is_some()
    });
    rt
}

fn wait(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if ready(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(ready(rt), "waited for {what}");
}

fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// Where the message box is drawn: the column keyed `prompt-` and its
/// pane's number.
fn message_box(rt: &Runtime<App>) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .and_then(|key| key.strip_prefix("prompt-"))
                    .is_some_and(|pane| pane.parse::<u64>().is_ok())
        })
        .expect("the message box")
        .rect
}

fn middle([_, y, _, h]: [f32; 4]) -> f32 {
    y + h / 2.
}

#[test]
fn the_summarizer_words_stand_after_the_model_in_the_box_row() {
    let rt = summarizing("chat-summarizer-running", (1728., 1080.));
    let line = rect_of(&rt, SUMMARIZER_KEY).expect("the summarizer's line");
    let card = message_box(&rt);
    let field = rect_of(&rt, "prompt-words").expect("the box's words");
    assert!(
        line[1] >= field[1] + field[3] && line[1] + line[3] <= card[1] + card[3],
        "the line {line:?} stands in the box {card:?} under its words {field:?}"
    );
    let model = rect_of(&rt, "model").expect("the model");
    assert!(
        (middle(line) - middle(model)).abs() <= 1.,
        "the line {line:?} stands in the model's row {model:?}"
    );
    // Nothing touches: the mark keeps clear of the model's, or the plan
    // mark's, hover fill.
    let before = rect_of(&rt, "plan-mark").unwrap_or(model);
    let mark = rect_of(&rt, SUMMARIZER_MARK_KEY).expect("the summarizer's mark");
    assert!(
        mark[0] - (before[0] + before[2]) >= S8,
        "the mark {mark:?} touches what stands before it {before:?}"
    );
    let buttons = rect_of(&rt, "composer-buttons").expect("the box's buttons");
    assert!(line[0] + line[2] <= buttons[0]);
    let words = element(&rt, SUMMARIZER_WORDS_KEY).unwrap();
    assert_eq!(words.text.as_deref(), Some("Summarizing · 340 of 880"));
    assert!(!words.text_cut, "the words fit a wide box whole");
}

#[test]
fn the_summarizer_words_say_the_whole_sentence_to_a_screen_reader_and_on_hover() {
    let rt = summarizing("chat-summarizer-running", (1728., 1080.));
    let whole = "Magic Context is summarizing older messages · 340 of 880";
    let line = element(&rt, SUMMARIZER_KEY).unwrap();
    assert_eq!(line.label.as_deref(), Some(whole));
    assert_eq!(line.help.as_deref(), Some(whole));
    let tree = rt.accessibility_tree();
    let spoken = tree
        .nodes
        .iter()
        .find(|(_, node)| node.author_id() == Some(SUMMARIZER_KEY))
        .expect("the line is in the accessibility tree")
        .1
        .label()
        .map(|label| label.to_owned());
    assert_eq!(spoken.as_deref(), Some(whole));
}

/// As the window narrows, the summarizer's words end in an ellipsis while
/// the model's name stays whole, at every width the words still show.
#[test]
fn a_narrow_box_cuts_the_summarizer_words_before_the_model_name() {
    let mut rt = summarizing("chat-summarizer-failed", (1280., 800.));
    let cut = |rt: &Runtime<App>, key: &str| element(rt, key).expect(key).text_cut;
    assert!(
        !cut(&rt, SUMMARIZER_WORDS_KEY) && !cut(&rt, "model-words"),
        "both fit whole at 1280 points"
    );
    let mut first_cut = None;
    // Down to a width where the words are cut to a few letters but not yet
    // to nothing.
    for width in (480..1280).rev().step_by(20) {
        let width = width as f32;
        rt.set_viewport((width, 800.), 1.);
        settle(&mut rt, 3);
        let words = element(&rt, SUMMARIZER_WORDS_KEY).expect("the words stay");
        assert!(
            !cut(&rt, "model-words"),
            "at {width} points the model's name is cut while the summarizer's words \
             still show {} points",
            words.rect[2]
        );
        if words.text_cut {
            assert!(words.truncate, "the cut words end in an ellipsis");
            first_cut.get_or_insert(width);
        }
        let line = rect_of(&rt, SUMMARIZER_KEY).unwrap();
        let buttons = rect_of(&rt, "composer-buttons").unwrap();
        assert!(
            line[0] + line[2] <= buttons[0],
            "at {width} points the line {line:?} runs into the buttons {buttons:?}"
        );
    }
    assert!(first_cut.is_some(), "the summarizer's words were never cut");
    assert!(
        element(&rt, SUMMARIZER_WORDS_KEY).unwrap().rect[2] > 0.,
        "the narrowest width checked leaves some of the words"
    );
}
