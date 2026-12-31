use alfonso_core::panes::doctor::Card;
use alfonso_core::visible_text;
use rune::{Cursor, El, col, row, text};

use super::{super::active_mut, step_copy_key};
use crate::dialog::Dialog;
use crate::icons;
use crate::palette::Palette;
use crate::state::InWindow;
use crate::ui::scale::{CODE_SMALL, FILE_OPEN_LABEL, RADIUS_CONTROL, S4, S6, S8, S10, S16, TEXT};
use crate::ui::{icon, pressable};

pub(in crate::dialog::doctor) struct CopiedStep {
    finding: String,
    step: usize,
    value: String,
    pub(in crate::dialog::doctor) until: f64,
}

fn words(value: &str, tone: rune::Color) -> El {
    text(value)
        .font(TEXT)
        .color(tone)
        .wrap()
        .wrap_anywhere()
        .min_w(0.)
}

pub(super) fn detail(value: &str, index: usize, p: &Palette) -> El {
    // The card's accessible description already says these words.
    words(value, p.ink_2)
        .key(format!("doctor-finding-detail-{index}"))
        .w_full()
        .a11y_hidden()
}

pub(super) fn steps(s: &InWindow, card: &Card, index: usize) -> Option<El> {
    let p = &s.palette;
    let total = card.steps.len();
    let instruction = card.terminal_instruction()?;
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(S6)
            .child(words(instruction, p.ink_2).w_full())
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .px(S10)
                    .py(S8)
                    .gap(S6)
                    .radius(RADIUS_CONTROL)
                    .fill(p.paper)
                    .children(card.steps.iter().enumerate().map(|(i, value)| {
                        let shown = visible_text::plain(value, false);
                        let copy = (shown == *value).then(|| copy_button(s, card, index, i, value));
                        row()
                            .w_full()
                            .min_w(0.)
                            .shrink()
                            .gap(S8)
                            .children((total > 1).then(|| {
                                text((i + 1).to_string())
                                    .font(CODE_SMALL)
                                    .color(p.ink_3)
                                    .a11y_hidden()
                            }))
                            .child(
                                text(shown)
                                    .font(CODE_SMALL)
                                    .color(p.ink)
                                    .key(format!("doctor-step-{index}-{i}"))
                                    .min_w(0.)
                                    .grow(1.)
                                    .shrink()
                                    .wrap()
                                    .wrap_anywhere(),
                            )
                            .children(copy)
                    })),
            ),
    )
}

fn copy_button(s: &InWindow, card: &Card, index: usize, step: usize, value: &str) -> El {
    let p = &s.palette;
    let copied = match &*s.windows.get(s.id()).dialog {
        Some(Dialog::Doctor(opened)) => opened.copied_step.as_ref().is_some_and(|last| {
            last.finding == card.key && last.step == step && last.value == value
        }),
        _ => false,
    };
    let action = if copied { "Copied" } else { "Copy" };
    let label = if card.steps.len() == 1 {
        format!("{action}: {value}")
    } else {
        format!(
            "{action}, step {} of {}: {value}",
            step + 1,
            card.steps.len()
        )
    };
    let finding = card.key.clone();
    let value = value.to_owned();
    pressable(
        row()
            .key(step_copy_key(index, step))
            .role("button")
            .label(label)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .h(S16)
            .px(S4)
            .gap(S4)
            .center_y()
            .radius(RADIUS_CONTROL)
            .hover(p.sheet_2)
            .child(
                icon(
                    if copied { &icons::CHECK } else { &icons::COPY },
                    S10,
                    p.ink_2,
                )
                .a11y_hidden(),
            )
            .children(copied.then(|| {
                text("Copied")
                    .font(FILE_OPEN_LABEL)
                    .color(p.ink_2)
                    .a11y_hidden()
            })),
        move |s, tx| {
            let finding = finding.clone();
            let value = value.clone();
            crate::panes::document::outside::copy_text_then(
                s,
                value.clone(),
                tx,
                move |s, window, result, tx| {
                    if result.is_err() {
                        return;
                    }
                    let clock = crate::shared_clock::now(s, tx);
                    let until = clock.seconds() + 2.0;
                    if let Some(opened) = active_mut(s, window) {
                        opened.copied_step = Some(CopiedStep {
                            finding,
                            step,
                            value,
                            until,
                        });
                        tx.wake_at(clock.wake(until));
                    }
                },
            );
        },
    )
}
