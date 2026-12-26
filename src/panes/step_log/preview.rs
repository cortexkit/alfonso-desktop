//! A pointer-only card placed beside the step row it summarizes.

use std::time::Duration;

use alfonso_core::panes::work_side::SideTab;
use alfonso_core::step_log::{OpenedStep, PartCard};
use rune::{Align, Color, Cx, El, Side, col, el, row};

use super::draw::{mono, words};
use super::{Log, head_key, step};
use crate::dialog::{Dialog, work};
use crate::palette::Palette;
use crate::shown::Shown;
use crate::state::{App, Which};
use crate::ui::scale::{S4, S6, S8, S10};
use crate::ui::{REGULAR, SEMIBOLD};

/// How long the pointer rests on a row before its preview shows.
pub(crate) const REST: Duration = Duration::from_millis(400);
pub(crate) const WIDTH: f32 = 400.;
const PARTS: usize = 3;
const LINES: usize = 4;

/// A preview card placed beside the row it summarizes: a head line, a rule,
/// the body, then a quiet line saying what a click does. The step log and the
/// Notes pane share it, so their previews look alike.
pub(crate) struct Card<'a> {
    pub key: &'static str,
    pub anchor: String,
    pub side: Side,
    pub gap: f32,
    pub width: f32,
    pub head: El,
    /// The card's middle, top to bottom; what runs past its room is cut off.
    pub body: Vec<El>,
    /// What the body leaves out, at the card's foot; empty when nothing is.
    pub more: String,
    pub open: &'a str,
}

impl Card<'_> {
    pub(crate) fn draw(self, p: &Palette) -> El {
        let panel = col()
            .key(self.key)
            .anchored_fit(self.anchor, self.side, Align::Start, self.gap)
            .a11y_hidden()
            .hover_passes_below()
            .w(self.width)
            .padding(14.)
            .gap(S10)
            .child(self.head)
            .child(el().w_full().h(1.).fill(p.rule))
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .min_h(0.)
                    .shrink()
                    .gap(S10)
                    .clip_rounded(0.)
                    .children(self.body),
            )
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(words(self.more, 11., REGULAR, p.ink_3))
                    .child(words(self.open, 11., REGULAR, p.ink_3)),
            );
        crate::ui::floating(panel, p, 10.)
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Target {
    pane: u64,
    key: Log,
    id: String,
}

#[derive(Default)]
pub(super) struct Hover(Shown<Option<Target>>);

fn hovered(s: &App) -> &Shown<Option<Target>> {
    &Shown::peek(&s.panes.step_log).1.0
}

fn set(s: &mut App, target: Option<Target>) {
    if Shown::peek(hovered(s)) != &target {
        *Shown::quiet(&mut s.panes.step_log).1.0 = target;
    }
}

pub(super) fn clear(s: &mut App) {
    set(s, None);
}

pub(super) fn watch(head: El, pane: u64, key: &Log, id: &str) -> El {
    let target = Target {
        pane,
        key: key.clone(),
        id: id.into(),
    };
    head.hover_delays(REST, Duration::ZERO)
        .on_hover_change(move |s: &mut App, inside, tx| {
            let held = Shown::peek(hovered(s));
            if inside && held.as_ref() != Some(&target) {
                set(s, Some(target.clone()));
            } else if !inside && held.as_ref() == Some(&target) {
                clear(s);
            } else {
                tx.live_only();
            }
        })
}

pub(super) fn stage(s: &mut App, pane: u64, key: &Log, id: &str) {
    set(
        s,
        Some(Target {
            pane,
            key: key.clone(),
            id: id.into(),
        }),
    );
}

pub(crate) fn draw(s: &App, which: impl Which, cx: &Cx<App>, layer: &mut Vec<El>) {
    let Some(Target { pane, key, id }) = hovered(s).as_ref() else {
        return;
    };
    let beside_work = *pane == work::PANE;
    if !matches!(
        (&*s.windows.get(which).dialog, beside_work),
        (Some(Dialog::Work(_)), true) | (None, false)
    ) {
        return;
    }
    let anchor = head_key(*pane, id);
    let Some([left, ..]) = cx.layout(&anchor) else {
        return;
    };
    let gap = if beside_work { 10. } else { 4. };
    // Fit to the transcript side before asking Rune to place the card, so
    // a narrow transcript never makes it flip across the Steps column.
    let width = if beside_work {
        if s.work_side.tab != SideTab::Steps || !s.work_side.open() {
            return;
        }
        WIDTH.min(left - gap - 8.)
    } else {
        WIDTH
    };
    if width <= 0. {
        return;
    }
    let around = super::around_in(s, which, *pane, key);
    let Some((line, opened)) = step(s, (key, &around), id, false, |_| false) else {
        return;
    };
    let p = &s.palette;
    let head = row()
        .w_full()
        .min_w(0.)
        .shrink()
        .gap(S8)
        .center_y()
        .child(
            mono(
                line.dated(s.fleet_model().now, s.zone()),
                12.,
                REGULAR,
                p.ink_3,
            )
            .nowrap(),
        )
        .children(
            line.from
                .map(|from| words(from, 13., SEMIBOLD, p.ink).nowrap()),
        )
        .child(
            words(line.text, 13., SEMIBOLD, p.ink)
                .min_w(0.)
                .shrink()
                .grow(1.)
                .truncate(),
        )
        .children(line.figures.map(|f| {
            // The figures say in words what the arrows and any "≈" mean.
            words(f.tokens, 12., REGULAR, p.ink_3)
                .nowrap()
                .role("label")
                .label(f.tokens_label)
        }));
    let (body, more) = match opened {
        Some(OpenedStep::Message(message)) => {
            let more = message.parts.len().saturating_sub(PARTS);
            let parts = message
                .parts
                .into_iter()
                .take(PARTS)
                .map(|shown| part(shown.card, p))
                .collect();
            (parts, more)
        }
        Some(OpenedStep::RunnerWritten(detail)) => (vec![excerpt(&detail, p.ink_2)], 0),
        None => (Vec::new(), 0),
    };
    let card = Card {
        key: "step-preview",
        anchor,
        side: if beside_work {
            Side::Left
        } else {
            Side::Bottom
        },
        gap,
        width,
        head,
        body,
        more: if more == 0 {
            String::new()
        } else {
            format!("{more} more {}", if more == 1 { "part" } else { "parts" })
        },
        open: "Click to open the step",
    };
    layer.push(card.draw(p));
}

fn first_lines(text: &str, n: usize) -> (String, bool) {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let excerpt = lines.by_ref().take(n).collect::<Vec<_>>().join("\n");
    (excerpt, lines.next().is_some())
}

/// The first few lines of `text`, ending in "…" when there are more.
pub(crate) fn excerpt(text: &str, ink: Color) -> El {
    let (mut text, cut) = first_lines(text, LINES);
    if cut {
        text.push_str(" …");
    }
    words(text, 12., REGULAR, ink)
        .min_w(0.)
        .wrap()
        .max_lines(LINES)
}

fn part(card: PartCard, p: &Palette) -> El {
    let caption = |t: &str| words(t.to_uppercase(), 10.5, SEMIBOLD, p.ink_3).max_lines(1);
    match card {
        PartCard::Text { title, body, .. } => col()
            .gap(3.)
            .child(caption(title))
            .child(excerpt(&body.text, p.ink_2)),
        PartCard::Quiet { title, text } => col()
            .gap(3.)
            .child(caption(title))
            .child(excerpt(&text, p.ink_3)),
        PartCard::Call(call) => {
            let input: &str = match &call.input {
                Ok((text, _)) => text,
                Err(note) => note,
            };
            let (input, _) = first_lines(input, 3);
            let input_lines = input.lines().count();
            let out_lines = (LINES - input_lines).min(2);
            let code = |text, ink, n| {
                mono(text, 11.5, REGULAR, ink)
                    .min_w(0.)
                    .wrap_anywhere()
                    .max_lines(n)
            };
            col().gap(S4).child(caption(&call.tool)).child(
                col()
                    .w_full()
                    .px(S8)
                    .py(S6)
                    .gap(S4)
                    .radius(6.)
                    .fill(p.sheet_2)
                    .children((input_lines > 0).then(|| code(input, p.ink_2, input_lines)))
                    .children(call.output.map(|(_, out)| {
                        code(
                            format!("→ {}", first_lines(&out.text, out_lines).0),
                            p.ink_3,
                            out_lines,
                        )
                    })),
            )
        }
    }
}
