//! The safety question of a `ck` that says what each level means: the levels
//! as Settings' own Safety level page draws them, and under them what the
//! chosen one means here, module by module.

use alfonso_core::panes::setup::safety::{EVERY_SETTING, marks, with_caption, with_spoken};
use alfonso_core::setup::{Choice, Point, Question};
use rune::{Color, El, TextStyle, Tx, col, text};

use super::Opened;
use super::draw::{caption, choice_key};
use crate::palette::Palette;
use crate::state::{App, InWindow};
use crate::ui::choice_card::{Card, Mark, choice_card_led};
use crate::ui::fold::fold_head;
use crate::ui::pressable;
use crate::ui::scale::{
    BODY, CODE, RADIUS_CARD, S2, S6, S8, S10, S12, S16, TOOL_TITLE as MODULE_NAME,
};

pub(super) const LEVELS: &str = "setup-safety-levels";
pub(super) const FOLD: &str = "setup-safety-every-setting";
/// The settings the fold shows.
const SETTINGS: &str = "setup-safety-settings";

pub(super) fn draw(s: &InWindow, opened: &Opened, question: &Question) -> El {
    let current = super::current(s, s.id(), question);
    col()
        .w_full()
        .min_w(0.)
        .pt(S6)
        .gap(S16)
        .child(levels(s, question, current))
        .children(
            question
                .choices
                .get(current)
                .map(|level| meaning(s, opened, question, level)),
        )
}

/// The levels as one choice: arrows move between them, and Tab stops only on
/// the chosen one.
fn levels(s: &InWindow, question: &Question, current: usize) -> El {
    col()
        .key(LEVELS)
        .role("radiogroup")
        .label(question.title.clone())
        .focus_group()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .children(question.choices.iter().enumerate().map(|(at, level)| {
            let mut sentences = level.detail.iter().filter(|line| !line.is_empty());
            let lead = sentences.next();
            let rest: Vec<String> = sentences.cloned().collect();
            choice_card_led(
                s,
                Card {
                    key: choice_key(at),
                    label: &level.label,
                    detail: &rest,
                    mark: Mark::Radio(at == current),
                    current: at == current,
                    aside: marks(level),
                    note: None,
                    danger: level.tone.is_some(),
                },
                lead.map(String::as_str),
                move |s, tx| super::pick(s, at, tx),
            )
            .focus_selected(at == current)
            .on_focus_change(move |s: &mut App, focused, tx: &mut Tx| {
                if focused {
                    super::landed(s, at, tx);
                }
            })
        }))
}

/// What the chosen level means: its lines under each module's name, and
/// last, behind a fold, every setting it writes.
fn meaning(s: &InWindow, opened: &Opened, question: &Question, level: &Choice) -> El {
    let p = &s.palette;
    let points = (!level.points.is_empty()).then(|| {
        col()
            .role("group")
            .label(with_spoken(&level.label))
            .w_full()
            .min_w(0.)
            .gap(S12)
            .child(
                caption(p, &with_caption(&level.label))
                    .role("heading")
                    .label(with_spoken(&level.label)),
            )
            .children(level.points.iter().map(|point| module(p, point)))
    });
    let every = (!level.every_setting.is_empty()).then(|| {
        let open = opened.every_setting.as_ref() == Some(&question.id);
        col()
            .w_full()
            .min_w(0.)
            .items_start()
            .gap(S8)
            .child(pressable(
                fold_head(p, EVERY_SETTING, open).key(FOLD),
                |s, tx| super::fold_every_setting(s, SETTINGS, tx),
            ))
            .children(open.then(|| settings(p, &level.every_setting)))
    });
    col()
        .w_full()
        .min_w(0.)
        .gap(S16)
        .children(points)
        .children(every)
}

fn module(p: &Palette, point: &Point) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(S2)
        .child(
            line(&point.name, MODULE_NAME, p.ink)
                .role("heading")
                .label(point.name.clone()),
        )
        .children(point.lines.iter().map(|words| line(words, BODY, p.ink_2)))
}

fn settings(p: &Palette, lines: &[String]) -> El {
    col()
        .key(SETTINGS)
        .w_full()
        .min_w(0.)
        .px(S12)
        .py(S10)
        .radius(RADIUS_CARD)
        .fill(p.sheet_2)
        .border(1., p.rule)
        .border_layout()
        .children(
            lines
                .iter()
                .map(|words| line(words, CODE, p.ink_2).wrap_anywhere()),
        )
}

fn line(words: &str, style: TextStyle, ink: Color) -> El {
    text(words).font(style).color(ink).w_full().min_w(0.).wrap()
}
