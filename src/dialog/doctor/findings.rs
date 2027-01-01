use std::borrow::Cow;
use std::rc::Rc;

use alfonso_core::doctor::check::Advice;
use alfonso_core::doctor::fix::FixStep;
use alfonso_core::panes::doctor::fix::{Action, Back, OUTCOMES_HEADING, Outcome, Panel};
use alfonso_core::panes::doctor::{
    Body, Card, Fold, FoldRow, GroupRow, Mark, Notice, REPORT, Results, Row,
};
use alfonso_core::{spoken, visible_text};
use rune::{
    Color, Cursor, El, GrowthSpec, LiveRegion, Mods, Phase, PhysicalInput, ScrollSpec, TextStyle,
    col, el, row, text,
};
use rune_kit::{Loader, ScrollBar};

use super::{INSET, Opened, fix, toggle};
use crate::dialog::frame_text;
use crate::icons;
use crate::panes::LINE_HEIGHT;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{
    CONTROL_REGULAR, CONTROL_SMALL, DOCTOR_PROGRESS, DOCTOR_PROGRESS_HEIGHT, RADIUS_CARD,
    RADIUS_CONTROL, S2, S4, S6, S8, S10, S12, S16, S24,
};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon, pressable};

mod advice;
pub(super) use advice::CopiedStep;

pub(super) const VIEWPORT: &str = "doctor-findings-scroll";
const LIST: &str = "doctor-findings-rows";
pub(super) const NOTICE_COPY: &str = "doctor-copy-upgrade";

pub(super) fn result_key(index: usize) -> String {
    format!("doctor-result-{index}")
}
pub(super) fn card_row_key(key: &str) -> String {
    format!("doctor-finding-{key}")
}
pub(super) fn card_key(key: &str) -> String {
    format!("doctor-card-{key}")
}
pub(super) const BACK_ROW: &str = "doctor-back-row";

pub(super) fn is_control(id: &str) -> bool {
    [
        "doctor-offer-",
        "doctor-apply-",
        "doctor-cancel-",
        "doctor-card-",
        "doctor-copy-",
    ]
    .iter()
    .any(|prefix| id.starts_with(prefix))
        || [
            fold_key(Fold::Fine),
            fold_key(Fold::NoChecks),
            fold_key(Fold::NotChecked),
        ]
        .contains(&id)
}
pub(super) fn copy_key(index: usize, command: usize) -> String {
    format!("doctor-copy-{index}-{command}")
}
pub(super) fn step_copy_key(index: usize, step: usize) -> String {
    format!("doctor-copy-step-{index}-{step}")
}
pub(super) const fn fold_key(kind: Fold) -> &'static str {
    match kind {
        Fold::Fine => "doctor-fine",
        Fold::NoChecks => "doctor-no-checks",
        Fold::NotChecked => "doctor-not-checked",
    }
}

pub(super) fn heading(s: &App, words: &str) -> El {
    frame_text(words, 11., 11. * LINE_HEIGHT, MEDIUM, s.palette.ink_3).role("heading")
}

fn plain(words: impl Into<String>, size: f32, line: f32, weight: f32, ink: Color) -> El {
    text(words.into())
        .font(TextStyle::new(size, weight).lh(line))
        .color(ink)
        .w_full()
        .min_w(0.)
        .wrap()
        .wrap_anywhere()
}

enum Item {
    Group(GroupRow, bool),
    Finding(Box<Card>, usize, Option<Action>, Option<Outcome>),
    Fold(FoldRow, usize, bool),
    Detail(String, Fold),
    Count(String),
    Back(Back),
}

struct ListItem {
    id: String,
    item: Item,
}

fn count(s: &App, words: &str) -> El {
    text(words)
        .font(TextStyle::new(16., SEMIBOLD).lh(16. * LINE_HEIGHT))
        .key("doctor-count")
        .color(s.palette.ink)
}

fn results(opened: &Opened, result: Results, panel: &mut Panel) -> (Option<String>, Vec<ListItem>) {
    let mut items = Vec::new();
    let prefix = panel.retained.len();
    for (i, entry) in panel.retained.drain(..).enumerate() {
        let action = panel.actions.remove(&entry.card.key);
        items.push(ListItem {
            id: card_row_key(&entry.card.key),
            item: Item::Finding(Box::new(entry.card), i, action, Some(entry.outcome)),
        });
    }
    let mut count = Some(result.count);
    if prefix != 0 {
        items.push(ListItem {
            id: "doctor-retained-count".into(),
            item: Item::Count(count.take().unwrap()),
        });
    }
    let mut back = panel.back.take();
    for (index, row) in result.rows.into_iter().enumerate() {
        let i = index + prefix;
        let id = result_key(i);
        match row {
            Row::Card(card) => {
                let id = card_row_key(&card.key);
                let action = panel.actions.remove(&card.key);
                let outcome = panel.outcomes.remove(&card.key);
                items.push(ListItem {
                    id,
                    item: Item::Finding(Box::new(card), i, action, outcome),
                });
            }
            Row::Fold(mut fold) => {
                items.extend(back.take().map(|back| ListItem {
                    id: BACK_ROW.into(),
                    item: Item::Back(back),
                }));
                let kind = fold.kind;
                let open = opened.open(kind);
                let detail = std::mem::take(&mut fold.lines);
                items.push(ListItem {
                    id,
                    item: Item::Fold(fold, i, open),
                });
                if open {
                    for (j, line) in detail.into_iter().enumerate() {
                        items.push(ListItem {
                            id: format!("doctor-detail-{i}-{j}"),
                            item: Item::Detail(line, kind),
                        });
                    }
                }
            }
        }
    }
    items.extend(back.map(|back| ListItem {
        id: BACK_ROW.into(),
        item: Item::Back(back),
    }));
    (count, items)
}

pub(super) fn column(s: &InWindow, opened: &Opened, mut panel: Panel, width: f32) -> El {
    let window = s.id();
    let p = &s.palette;
    let heading = panel.view.body.heading();
    let has_kept_results = !panel.retained.is_empty();
    let report = panel.view.body.results().is_some();
    let empty = (None, Vec::new());
    let body = std::mem::replace(&mut panel.view.body, Body::Checking(Vec::new()));
    let (notice, (found, items)) = match body {
        Body::Checking(groups) => {
            let mut items = Vec::new();
            for mut group in groups {
                let children = std::mem::take(&mut group.failures);
                items.push(ListItem {
                    id: format!("doctor-check-{}", group.id),
                    item: Item::Group(group, false),
                });
                items.extend(children.into_iter().map(|group| ListItem {
                    id: format!("doctor-check-{}", group.id),
                    item: Item::Group(group, true),
                }));
            }
            (None, (None, items))
        }
        Body::Results(list) => (None, results(opened, list, &mut panel)),
        Body::CantRun {
            notice: failure,
            kept,
        } => (
            Some(notice(s, failure)),
            kept.map_or(empty, |list| results(opened, list, &mut panel)),
        ),
    };
    let cursor = opened.cursor;
    let utc = opened.recording.is_some();
    let preview = opened.fix.preview;
    let armed = opened
        .fix
        .steps
        .as_ref()
        .is_some_and(|key| fix::assistive_ready(opened, key));
    let items = Rc::new(items);
    let view_items = Rc::clone(&items);
    let list = col()
        .key(LIST)
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            items.len(),
            48.,
            move |_: &App, i| Cow::Owned(items[i].id.clone()),
            move |s: &App, i| {
                // Rune builds the rows in sight later, handing each the app.
                let s = &InWindow::new(s, window);
                match &view_items[i].item {
                    Item::Group(group, nested) => group_row(s, group, *nested),
                    Item::Finding(card, index, action, outcome) => finding(
                        s,
                        card,
                        *index,
                        cursor == Some(*index),
                        CardState {
                            action: action.as_ref(),
                            outcome: outcome.as_ref(),
                            utc,
                            preview,
                            armed,
                        },
                    ),
                    Item::Count(words) => col()
                        .w_full()
                        .gap(S12)
                        .pb(S12)
                        .children(heading.map(|title| self::heading(s, title)))
                        .child(count(s, words)),
                    Item::Back(back) => back_row(s, back),
                    // The virtual list supplies the root key, so the disclosure
                    // button needs its own place below that root for focus.
                    Item::Fold(fold, index, open) => {
                        col()
                            .w_full()
                            .child(fold_row(s, fold, *open, cursor == Some(*index)))
                    }
                    Item::Detail(line, fold) => col()
                        .w_full()
                        .pl(S24)
                        .pb(S4)
                        .role("listitem")
                        .label(fold.spoken(line))
                        .child(plain(line, 12., 17., REGULAR, s.palette.ink_2).a11y_hidden()),
                }
            },
        )
        .virtual_overscan(0.25, 0.25);
    let scroll = col()
        .key(VIEWPORT)
        .w_full()
        .grow(1.)
        .shrink()
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .min_w(0.)
                .px(INSET)
                .py(S16)
                .gap(S12)
                .children(notice)
                .children(heading.map(|words| {
                    self::heading(
                        s,
                        if has_kept_results {
                            OUTCOMES_HEADING
                        } else {
                            words
                        },
                    )
                }))
                .children(found.as_deref().map(|words| count(s, words)))
                .child(list),
        )
        .scroll_bar(&s.kit);
    col()
        .key("doctor-findings")
        .w(width)
        .shrink()
        .min_w(0.)
        .min_h(0.)
        .child(scroll)
        .children(report.then(|| {
            col().w_full().px(INSET).py(S12).child(plain(
                REPORT,
                12.,
                12. * LINE_HEIGHT,
                REGULAR,
                p.ink_3,
            ))
        }))
}

fn mark(s: &App, mark: Mark) -> El {
    let p = &s.palette;
    let (glyph, tone) = match mark {
        Mark::Checking => {
            return Loader::new()
                .size(16.)
                .color(p.ink_2)
                .build(&s.kit)
                .a11y_hidden();
        }
        Mark::Waiting => (&icons::CIRCLE_DASHED, p.ink_4),
        Mark::Fine => (&icons::CHECK, p.ok),
        Mark::Warning => (&icons::CIRCLE_ALERT, p.warn),
        Mark::Error => (&icons::CIRCLE_ALERT, p.danger),
        Mark::Info => (&icons::CIRCLE_ALERT, p.ink_3),
        Mark::NotChecked => (&icons::MINUS, p.ink_4),
    };
    icon(glyph, 16., tone).a11y_hidden()
}

fn group_row(s: &App, group: &GroupRow, nested: bool) -> El {
    let p = &s.palette;
    let failure = nested || group.mark == Mark::Warning;
    let quiet = group.quiet.as_deref().map(|quiet| {
        if failure {
            plain(quiet, 12., 17., REGULAR, p.ink_3).shrink()
        } else {
            frame_text(quiet, 12., 17., REGULAR, p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
        }
    });
    row()
        .w_full()
        .min_w(0.)
        .shrink()
        .pl(if nested { 26. } else { 0. })
        .py(5.)
        .gap(S10)
        .center_y()
        .role("listitem")
        .label(group.mark.label(&group.title))
        .child(mark(s, group.mark))
        .child(
            frame_text(
                &group.title,
                13.,
                19.,
                REGULAR,
                if group.mark == Mark::Waiting {
                    p.ink_3
                } else {
                    p.ink
                },
            )
            .min_w(0.)
            .shrink()
            .truncate()
            .a11y_hidden(),
        )
        .children(
            group
                .progress
                .as_deref()
                .map(|words| frame_text(words, 12., 17., REGULAR, p.ink_3)),
        )
        .children(quiet)
}

struct CardState<'a> {
    action: Option<&'a Action>,
    outcome: Option<&'a Outcome>,
    utc: bool,
    preview: Option<f32>,
    armed: bool,
}

fn finding(s: &InWindow, card: &Card, index: usize, picked: bool, state: CardState<'_>) -> El {
    let p = &s.palette;
    if let Some(outcome) = state.outcome {
        let zone = if state.utc {
            alfonso_core::clock::Zone::Utc
        } else {
            s.clock.zone()
        };
        let now = s.fleet_model().now;
        if let Some(words) = outcome.fixed_line(|at| {
            let words = alfonso_core::model::written_at(at, now, zone);
            (!words.is_empty()).then_some(words)
        }) {
            return fixed_card(s, card, &words, picked);
        }
    }
    let outcome_words = match state.outcome {
        Some(Outcome::Error(words) | Outcome::Quiet(words) | Outcome::Skipped(words)) => {
            Some(words.as_str())
        }
        _ => None,
    };
    let label = outcome_words.map_or_else(
        || card.mark.label(&card.sentence),
        |words| result_label(card, words),
    );
    let words = plain(&card.sentence, 13., 19., MEDIUM, p.ink)
        .key(format!("doctor-sentence-{index}"))
        .a11y_hidden();
    let explanation = card.explanation.as_deref().map(|words| {
        row()
            .w_full()
            .min_w(0.)
            .shrink()
            .gap(S6)
            .child(icon(&icons::ARROW_RIGHT, 14., p.link_ink).a11y_hidden())
            .child(plain(words, 12., 17., REGULAR, p.link_ink).shrink())
    });
    let content = col()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .gap(S8)
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .child(words)
                .children(
                    card.detail
                        .as_ref()
                        .map(|detail| advice::detail(detail, index, p)),
                )
                .children(explanation),
        )
        .children(match state.outcome {
            Some(Outcome::Error(words)) => {
                Some(plain(words, 12., 17., REGULAR, p.danger).a11y_hidden())
            }
            Some(Outcome::Quiet(words) | Outcome::Skipped(words)) => {
                Some(plain(words, 12., 17., REGULAR, p.ink_3).a11y_hidden())
            }
            _ => None,
        })
        .children(
            state
                .action
                .map(|action| action_row(s, card, action, state.preview, state.armed)),
        )
        .children(advice::steps(s, card, index))
        .children(card.commands.iter().enumerate().map(|(i, advice)| {
            let copy = format!("Copy {}", advice.command);
            let spoken = spoken::about_text(&copy, &card.sentence, sentences::Language::English);
            command(s, advice, copy_key(index, i), spoken)
        }))
        .children(
            card.fix_note
                .as_deref()
                .map(|note| plain(note, 12., 17., REGULAR, p.ink_3)),
        );
    let group = row()
        .key(card_key(&card.key))
        .w_full()
        .min_w(0.)
        .shrink()
        .role("group")
        .label(label)
        .focusable(true)
        .tab_index(-1)
        .keyboard_focus_only()
        .px(14.)
        .py(S12)
        .gap(S10)
        .radius(12.)
        .fill(p.sheet)
        .border(1., if picked { p.item_ring } else { p.rule_2 })
        .border_layout()
        .child(el().pt(1.).child(mark(s, card.mark)))
        .child(content);
    let group = match &card.detail {
        Some(detail) => group.description(detail),
        None => group,
    };
    col().w_full().min_w(0.).pb(S12).child(group)
}

fn result_label(card: &Card, words: &str) -> String {
    format!("{} {words}", card.sentence)
}

fn fixed_card(s: &App, card: &Card, words: &str, picked: bool) -> El {
    let p = &s.palette;
    let line = row()
        .key(card_key(&card.key))
        .w_full()
        .min_w(0.)
        .shrink()
        .gap(S10)
        .px(14.)
        .py(S12)
        .radius(12.)
        .role("group")
        .label(result_label(card, words))
        .focusable(true)
        .tab_index(-1)
        .keyboard_focus_only()
        .fill(p.ok.alpha(0.10))
        .border(
            1.,
            if picked {
                p.item_ring
            } else {
                p.ok.alpha(0.35)
            },
        )
        .border_layout()
        .child(
            el().pt(1.)
                .child(icon(&icons::CIRCLE_CHECK, 16., p.ok).a11y_hidden()),
        );
    let description = col()
        .min_w(0.)
        .grow(1.)
        .shrink()
        .gap(S4)
        .child(plain(&card.sentence, 13., 19., MEDIUM, p.ink).a11y_hidden())
        .child(
            plain(words, 12., 17., REGULAR, p.ok)
                .key(format!("doctor-fixed-line-{}", card.key))
                .a11y_hidden(),
        );
    col()
        .w_full()
        .min_w(0.)
        .pb(S12)
        .child(line.child(description))
}

/// A finding's command, drawn with the Ask dialog's button style. `spoken`
/// is what a screen reader hears, which can say more than the words drawn.
fn command_button(
    s: &App,
    key: impl Into<String>,
    words: &str,
    spoken: &str,
    weight: Weight,
    size: Size,
    enabled: bool,
) -> El {
    action::button(&s.palette, words, weight, size, enabled)
        .key(key.into())
        .label(spoken)
}

/// A risky fix's Apply, outlined in the danger colour. It applies only
/// after a hold, whose progress fills it from the left.
fn hold_face(s: &App, key: &str, words: &str, spoken: &str) -> El {
    let p = &s.palette;
    row()
        .key(key.to_owned())
        .role("button")
        .label(spoken)
        .h(CONTROL_REGULAR)
        .px(S10)
        .radius(RADIUS_CONTROL)
        .center()
        .fill(p.sheet)
        .border(1., p.danger.alpha(0.6))
        .border_layout()
        .focusable(true)
        .disabled(false)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .child(frame_text(words, 12., 16., MEDIUM, p.danger).a11y_hidden())
}

fn cancel_button(s: &App, key: &str, words: &str, size: Size) -> El {
    pressable(
        command_button(
            s,
            fix::cancel_key(key),
            words,
            words,
            Weight::Plain,
            size,
            true,
        ),
        fix::cancel,
    )
}

fn apply_button(
    s: &InWindow,
    key: &str,
    words: &str,
    risky: bool,
    preview: Option<f32>,
    armed: bool,
) -> El {
    let window = s.id();
    let id = fix::apply_key(key);
    let apply = key.to_owned();
    let spoken = if armed {
        "Press again to apply the fix"
    } else {
        words
    };
    if !risky {
        return pressable(
            command_button(s, &id, words, spoken, Weight::Primary, Size::Form, true),
            move |s, tx| fix::apply_press(s, &apply, tx),
        );
    }
    let plain = hold_face(s, &id, words, spoken);
    let pointer = key.to_owned();
    let keyboard = key.to_owned();
    let progress = s.windows.get(window).holds.progress(&id).or(preview);
    plain
        .clip_rounded(6.)
        .children(progress.map(|value| {
            row()
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .a11y_hidden()
                .child(
                    el().grow(value.max(0.001))
                        .h_full()
                        .fill(s.palette.danger.alpha(0.3)),
                )
                .child(el().grow((1. - value).max(0.001)).h_full())
        }))
        .on_press(move |s: &mut App, tx: &mut rune::Tx| fix::apply_press(s, &apply, tx))
        .on_drag(move |s: &mut App, drag, tx| match drag.phase {
            Phase::Down => fix::down(
                s,
                &pointer,
                fix::Input::Pointer,
                alfonso_core::gate::Press::of_pointer(false, drag.clicks as usize),
                tx,
            ),
            Phase::Up => {
                fix::release(s, Some(fix::Input::Pointer), tx);
            }
            Phase::Move => {}
        })
        .on_key(move |s: &mut App, event, tx| {
            let Some(input) = fix::key_input(&event.key) else {
                return false;
            };
            if event.mods == Mods::default() && !tx.key_repeat() {
                let press = s.press_kind(&id, tx);
                fix::down(s, &keyboard, input, press, tx);
            }
            true
        })
        .on_key_up(fix::key_up)
        .on_physical_input(move |s: &mut App, input, tx| {
            if matches!(input, PhysicalInput::FocusLost) {
                fix::release(s, None, tx);
            }
            false
        })
}

fn action_row(s: &InWindow, card: &Card, action: &Action, preview: Option<f32>, armed: bool) -> El {
    let key = card.key.as_str();
    let p = &s.palette;
    match action {
        Action::Offered {
            button: label,
            spoken,
            note,
            disabled,
        } => {
            let control = command_button(
                s,
                fix::offer_key(key),
                label,
                // Every finding can have this button.
                &spoken::about_text(spoken, &card.sentence, sentences::Language::English),
                Weight::Primary,
                Size::Form,
                !disabled,
            );
            let select = key.to_owned();
            let control = if *disabled {
                control
            } else {
                pressable(control, move |s, tx| fix::open(s, &select, tx))
            };
            row()
                .w_full()
                .min_w(0.)
                .shrink()
                .gap(S10)
                .center_y()
                .child(control)
                .child(
                    frame_text(note, 12., 17., REGULAR, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
        }
        Action::Steps {
            heading,
            steps,
            risky,
            apply,
            cancel,
            quiet,
        } => col()
            .w_full()
            .min_w(0.)
            .px(S12)
            .py(S10)
            .gap(S8)
            .radius(RADIUS_CARD)
            .fill(p.paper)
            .child(frame_text(*heading, 12., 17., MEDIUM, p.ink).role("heading"))
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S4)
                    .children(steps.iter().enumerate().map(|(i, step)| {
                        let number = (i + 1).to_string();
                        row()
                            .w_full()
                            .min_w(0.)
                            .shrink()
                            .gap(S8)
                            .child(frame_text(number, 12., 17., REGULAR, p.ink_3).min_w(12.))
                            .child(plain(step, 12., 17., REGULAR, p.ink_2).shrink())
                    })),
            )
            .children(risky.as_deref().map(|risk| {
                row()
                    .w_full()
                    .min_w(0.)
                    .shrink()
                    .gap(S6)
                    .child(icon(&icons::TRIANGLE_ALERT, 14., p.warn).a11y_hidden())
                    .child(plain(risk, 12., 17., REGULAR, p.ink_2).shrink())
            }))
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .shrink()
                    .gap(S8)
                    .pt(S2)
                    .center_y()
                    .child(apply_button(s, key, apply, risky.is_some(), preview, armed))
                    .child(cancel_button(s, key, cancel, Size::Form))
                    .child(plain(*quiet, 12., 17., REGULAR, p.ink_3).shrink()),
            ),
        Action::Waiting {
            line,
            quiet,
            cancel,
        } => work_row(s, key, line, Some(quiet), *cancel, None),
        Action::Applying { line, step } => work_row(s, key, line, None, None, step.as_ref()),
        Action::Pending => el(),
    }
}

fn applying_line(s: &App, key: &str, step: &FixStep) -> El {
    row()
        .w_full()
        .min_w(0.)
        .shrink()
        .h(DOCTOR_PROGRESS_HEIGHT)
        .gap(S8)
        .child(
            text(&step.sentence)
                .font(DOCTOR_PROGRESS)
                .color(s.palette.ink)
                .nowrap()
                .key(format!("doctor-fix-progress-{key}"))
                .min_w(0.)
                .shrink()
                .truncate()
                .help(&step.sentence)
                .role("status")
                .label(&step.sentence)
                .live_region(LiveRegion::Polite),
        )
        .children(step.count.map(|(done, of)| {
            // Only the sentence belongs to the live region, so counts don't interrupt it.
            text(format!("{done} of {of}"))
                .key(format!("doctor-fix-count-{key}"))
                .font(DOCTOR_PROGRESS.features("'tnum' 1"))
                .color(s.palette.ink_3)
                .nowrap()
                .a11y_hidden()
        }))
}

fn work_row(
    s: &App,
    key: &str,
    line: &str,
    quiet: Option<&str>,
    cancel: Option<&str>,
    step: Option<&FixStep>,
) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .shrink()
        .gap(S10)
        .px(S12)
        .py(S10)
        .radius(RADIUS_CARD)
        .fill(p.paper)
        .child(el().pt(1.).child(mark(s, Mark::Checking)))
        .child(
            col()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .gap(S2)
                .child(step.map_or_else(
                    || plain(line, 12., 17., REGULAR, p.ink),
                    |step| applying_line(s, key, step),
                ))
                .children(quiet.map(|words| plain(words, 12., 17., REGULAR, p.ink_3))),
        )
        .children(cancel.map(|words| {
            col()
                .center_y()
                .child(cancel_button(s, key, words, Size::Compact))
        }))
}

fn back_row(s: &App, back: &Back) -> El {
    let p = &s.palette;
    col().w_full().min_w(0.).pb(S12).child(
        row()
            .w_full()
            .min_w(0.)
            .shrink()
            .gap(S10)
            .px(14.)
            .py(S10)
            .center_y()
            .radius(RADIUS_CARD)
            .fill(p.paper)
            .child(
                icon(&icons::ARROW_RIGHT, 16., p.ink_3)
                    .rotate(std::f32::consts::PI)
                    .a11y_hidden(),
            )
            .child(
                plain(&back.line, 12., 17., REGULAR, p.ink_2)
                    .shrink()
                    .grow(1.),
            )
            .child(pressable(
                command_button(
                    s,
                    fix::BACK_KEY,
                    back.button,
                    back.button,
                    Weight::Primary,
                    Size::Compact,
                    true,
                ),
                crate::dialog::close_pressed,
            )),
    )
}

/// An advice's command with its Copy, which a screen reader hears as `spoken`.
fn command(s: &App, advice: &Advice, key: String, spoken: String) -> El {
    let p = &s.palette;
    let value = advice.command.clone();
    let shown = visible_text::plain(&value, false);
    let copy = (shown == value).then(|| {
        pressable(
            row()
                .key(key)
                .role("button")
                .label(spoken)
                .focusable(true)
                .keyboard_focus_only()
                .cursor(Cursor::Pointer)
                .h(CONTROL_SMALL)
                .px(S6)
                .gap(S4)
                .center_y()
                .radius(RADIUS_CONTROL)
                .hover(p.sheet_2)
                .child(icon(&icons::COPY, 14., p.ink_2).a11y_hidden())
                .child(frame_text("Copy", 11., 15., MEDIUM, p.ink_2).a11y_hidden()),
            move |s, tx| {
                crate::panes::document::copy_text(s, value.clone(), tx);
            },
        )
    });
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .children((!advice.label.is_empty()).then(|| {
            plain(
                visible_text::plain(&advice.label, false),
                12.,
                17.,
                REGULAR,
                p.ink_2,
            )
        }))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .shrink()
                .pl(S10)
                .pr(S6)
                .py(S6)
                .gap(S8)
                .center_y()
                .radius(6.)
                .fill(p.paper)
                .border(1., p.rule)
                .border_layout()
                .child(
                    text(shown)
                        .font(TextStyle::new(11., REGULAR).mono().lh(17.))
                        .color(p.ink)
                        .min_w(0.)
                        .grow(1.)
                        .shrink()
                        .nowrap()
                        .truncate_middle(),
                )
                .children(copy),
        )
}

fn fold_row(s: &InWindow, fold: &FoldRow, open: bool, picked: bool) -> El {
    let window = s.id();
    let p = &s.palette;
    let kind = fold.kind;
    let title = kind.title();
    let glyph = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    pressable(
        row()
            .key(fold_key(kind))
            .w_full()
            .min_w(0.)
            .shrink()
            .center_y()
            .gap(S8)
            .py(S4)
            .role("button")
            .label(kind.spoken(title))
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .radius(4.)
            .hover(p.sheet_2)
            .fill(if picked {
                p.neutral_wash
            } else {
                Color::TRANSPARENT
            })
            .child(icon(glyph, 14., p.ink_3).a11y_hidden())
            .child(frame_text(title, 12., 17., MEDIUM, p.ink_2).a11y_hidden())
            .children((!open && !fold.quiet.is_empty()).then(|| {
                frame_text(&fold.quiet, 12., 17., REGULAR, p.ink_3)
                    .min_w(0.)
                    .shrink()
                    .truncate()
            })),
        move |s, _| toggle(s, window, kind),
    )
}

fn notice(s: &App, notice: Notice) -> El {
    let p = &s.palette;
    row()
        .key("doctor-run-notice")
        .w_full()
        .min_w(0.)
        .gap(S10)
        .px(14.)
        .py(S12)
        .radius(12.)
        .border(1., p.rule_2)
        .border_layout()
        .role("group")
        .label(Mark::NotChecked.label(&notice.sentence))
        .child(mark(s, Mark::Warning))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S8)
                .child(plain(notice.sentence, 13., 19., MEDIUM, p.ink).a11y_hidden())
                .children(
                    notice
                        .paths
                        .into_iter()
                        .map(|path| plain(path, 12., 17., REGULAR, p.ink_2)),
                )
                .children(notice.command.as_ref().map(|advice| {
                    let spoken = format!("Copy {}", advice.command);
                    command(s, advice, NOTICE_COPY.into(), spoken)
                })),
        )
}
