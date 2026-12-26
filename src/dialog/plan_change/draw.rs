//! The plan-change dialog: a head naming the Alfonso, with What it sees now;
//! the model, tools and instructions that changed, scrolled; a band that stays
//! in sight, saying when the plan applies by itself and what Apply now costs,
//! with Apply now and, while the runner can, the button that applies the plan
//! at its next context reduction; and the keys.

use alfonso_core::model::AgentState;
use alfonso_core::panes::plan_change::{
    self as rules, Apply, Line, Shown, TextGroup, ToolKind, ToolRow,
};
use alfonso_core::wire::plan_change::Pending;
use rune::{Color, Cursor, El, ScrollSpec, TextStyle, col, el, row, text};

use super::{
    APPLY, FootButton, LIST, NEXT_VIEW, NextViewPressed, Opened, Pressed, Read, SEE_NOW, apply,
    apply_next_view, opening_number, row_key, see_now, session, toggle,
};
use crate::dialog::{BODY_TAB, Foot, Frame, Ground, Head, Hint, Weight, foot_action, frame_text};
use crate::icons;
use crate::palette::Palette;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Painted, Size};
use crate::ui::scale::{self, RADIUS_CARD, S2, S4, S6, S8, S10, S12, S16};
use crate::ui::{MEDIUM, REGULAR, icon};

/// Apply now's keys: Command and Return on macOS, Control and Enter
/// elsewhere.
const APPLY_KEYS: &[&str] = if cfg!(target_os = "macos") {
    &["\u{2318}", "Return"]
} else {
    &["Ctrl", "Enter"]
};
/// The room at each side of the body's rows.
const GUTTER: f32 = 20.;
/// The band under the list, which stays in sight while the list scrolls.
pub(crate) const BAND: &str = "plan-band";
/// The line the band shows once Apply now was answered.
pub(crate) const ANSWER: &str = "plan-answer";
/// The line under a plan set for the next context reduction, saying when
/// it applies by itself if none has come.
pub(crate) const BY_ITSELF: &str = "plan-by-itself";

fn words(value: impl Into<String>, size: f32, ink: Color) -> El {
    // A name with no space to break at still wraps inside the dialog.
    text(value.into())
        .font(TextStyle::new(size, REGULAR).lh(size * crate::panes::LINE_HEIGHT))
        .color(ink)
        .min_w(0.)
        .wrap_anywhere()
}

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened, _window: [f32; 2]) -> Frame {
    let p = &s.palette;
    let agent = s.agent(&opened.agent);
    let name = agent.map_or(opened.agent.as_str(), |agent| agent.name.as_str());
    let title = rules::title(name);
    let (now, zone) = (s.fleet_model().now, s.zone());
    let mut head = Head::new(s, title.clone());
    head.tile = agent.map(|agent| crate::ui::avatar(s, agent, 32.).a11y_hidden());
    let action = opened.action(s);
    head.subtitle = match (&action, &opened.read) {
        (Some(state), Read::Shown { shown, .. }) if state.button() == rules::CLOSE => {
            rules::differences(shown)
        }
        (_, Read::Shown { pending, shown }) if pending.pending => {
            Some(rules::waiting_line(pending.since_ms, shown, now, zone))
        }
        _ => None,
    };
    let can_see = session(s, &opened.agent).is_some();
    head.commands.push(see_now_button(s, can_see));
    let hints: [Hint; 2] = [
        (&["\u{2191}", "\u{2193}"], rules::ROW_HINT),
        (&["Return"], rules::OPEN_HINT),
    ];
    let body = match &opened.read {
        Read::Reading => notice(rules::READING, p.ink_3),
        Read::Failed(reason) => notice(reason.clone(), p.danger),
        Read::Shown { pending, .. } if !pending.pending => {
            notice(rules::nothing_waits(name), p.ink_2)
        }
        Read::Shown { shown, .. } => shown
            .empty_line(name)
            .map_or_else(|| list(s, opened, shown), |line| notice(line, p.ink_2)),
    };
    let shortcut = action
        .as_ref()
        .is_some_and(Apply::takes_press)
        .then_some((APPLY_KEYS, rules::APPLY));
    if action.is_none() {
        // No button is drawn, so the shortcut has none to act for.
        opened.button.borrow_mut().last = std::rc::Weak::new();
    }
    Frame {
        width: rules::WIDTH,
        label: title,
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head,
        body: col()
            .w_full()
            .min_w(0.)
            .min_h(0.)
            .shrink()
            .child(body)
            .children(action.as_ref().map(|state| band(s, opened, name, state))),
        foot: Foot::new(hints.into_iter().chain(shortcut)),
    }
}

fn see_now_button(s: &App, enabled: bool) -> El {
    let control = action::with_icon(
        &s.palette,
        rules::SEE_NOW,
        Weight::Plain,
        Size::Form,
        Some(&icons::EYE),
        enabled,
    )
    .key(SEE_NOW);
    if enabled {
        crate::ui::pressable(control, see_now)
    } else {
        control
    }
}

/// A line in place of the list: reading, a failed read, or nothing to list.
fn notice(line: impl Into<String>, ink: Color) -> El {
    col()
        .key(LIST)
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .py(S16)
        .child(words(line, 12.5, ink))
}

/// A heading over one part of the list, with how many rows it has.
fn caption(s: &App, label: &str, count: Option<usize>) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .px(GUTTER)
        .pt(S16)
        .pb(S6)
        .gap(S8)
        .center_y()
        .child(frame_text(label.to_uppercase(), 10.5, 14., MEDIUM, p.ink_3))
        .children(count.map(|count| frame_text(count.to_string(), 12., 16., REGULAR, p.ink_3)))
}

fn list(s: &InWindow, opened: &Opened, shown: &Shown) -> El {
    let p = &s.palette;
    let window = s.id();
    let picked = opened.rows.picked;
    let mut list = col()
        .key(LIST)
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .shrink()
        .pb(S8)
        .scroll(ScrollSpec::default());
    if let Some((before, after)) = &shown.model {
        list = list.child(caption(s, rules::MODEL, None)).child(
            row()
                .key("plan-model")
                .w_full()
                .min_w(0.)
                .px(GUTTER)
                .py(S6)
                .gap(S8)
                .center_y()
                .child(
                    text(before.clone())
                        .font(scale::BODY)
                        .color(p.ink_3)
                        .strike(0, before.len(), None)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(icon(&icons::ARROW_RIGHT, 14., p.ink_4).a11y_hidden())
                .child(
                    frame_text(after.clone(), 13., 18., REGULAR, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                ),
        );
    }
    if !shown.tools.is_empty() {
        list = list
            .child(caption(s, rules::TOOLS, Some(shown.tools.len())))
            .children(
                shown
                    .tools
                    .iter()
                    .enumerate()
                    .map(|(at, tool)| tool_row(p, at, tool, picked == Some(at))),
            );
    }
    if !shown.texts.is_empty() {
        let first = shown.tools.len();
        list = list
            .child(caption(s, rules::INSTRUCTIONS, Some(shown.texts.len())))
            .children(shown.texts.iter().enumerate().map(|(at, group)| {
                text_row(
                    s,
                    window,
                    at,
                    group,
                    opened.rows.is_open(at),
                    picked == Some(first + at),
                    first + at,
                )
            }));
    }
    list
}

/// The ring round the row the arrows reached; a clear edge otherwise, so
/// the row keeps its size either way. The row stands a little inside the
/// gutter, so its words line up with the headings'.
fn ringed(row: El, picked: bool, p: &Palette) -> El {
    let row = row
        .w_full()
        .min_w(0.)
        .px(7.)
        .radius(RADIUS_CARD)
        .border(
            1.,
            if picked {
                p.picked_rule
            } else {
                Color::TRANSPARENT
            },
        )
        .border_layout();
    el().w_full().min_w(0.).px(GUTTER - 8.).child(row)
}

fn tool_row(p: &Palette, at: usize, tool: &ToolRow, picked: bool) -> El {
    let (glyph, tone) = match tool.kind {
        ToolKind::Changed => (&icons::PENCIL, p.ink_3),
        ToolKind::Added => (&icons::PLUS, p.ok),
        ToolKind::Removed => (&icons::MINUS, p.danger),
    };
    let removed = tool.kind == ToolKind::Removed;
    let name = text(tool.name.clone())
        .font(TextStyle::new(13., REGULAR).mono().lh(18.))
        .color(if removed { p.ink_3 } else { p.ink })
        .nowrap()
        .min_w(0.)
        .shrink()
        .truncate();
    let name = if removed {
        name.strike(0, tool.name.len(), None)
    } else {
        name
    };
    let spoken = match &tool.note {
        Some(note) => format!("{}: {}. {note}", tool.name, tool.sub),
        None => format!("{}: {}", tool.name, tool.sub),
    };
    ringed(
        col()
            .key(row_key(at))
            .role("listitem")
            .label(spoken)
            .py(5.)
            .gap(S4)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S10)
                    .center_y()
                    .child(
                        row()
                            .size(20., 20.)
                            .center()
                            .child(icon(glyph, 14., tone))
                            .a11y_hidden(),
                    )
                    .child(name)
                    .child(
                        frame_text(tool.sub.clone(), 12., 16., REGULAR, p.ink_3)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    ),
            )
            .children(
                tool.note
                    .clone()
                    .map(|note| words(note, scale::TEXT.size, p.ink_2).pl(30.)),
            ),
        picked,
        p,
    )
}

fn text_row(
    s: &InWindow,
    window: crate::state::WindowId,
    group_at: usize,
    group: &TextGroup,
    open: bool,
    picked: bool,
    at: usize,
) -> El {
    let p = &s.palette;
    let opens = group.opens();
    let line = row()
        .key(format!("plan-module-{group_at}"))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(
            icon(
                if open {
                    &icons::CHEVRON_DOWN
                } else {
                    &icons::CHEVRON_RIGHT
                },
                14.,
                if opens { p.ink_3 } else { p.ink_4 },
            )
            .a11y_hidden(),
        )
        .child(
            frame_text(group.module.clone(), 13., 18., MEDIUM, p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(
            frame_text(group.sub.clone(), 12., 16., REGULAR, p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    let spoken = format!("{}, {}", group.module, group.sub);
    let line = if opens {
        line.role("button")
            .label(spoken)
            .expanded(open)
            .focusable(true)
            .keyboard_focus_only()
            .tab_index(crate::dialog::BODY_TAB)
            .press_on_return()
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                toggle(s, window, group_at);
                tx.instant();
            })
    } else {
        line.role("listitem").label(spoken)
    };
    ringed(
        col()
            .key(row_key(at))
            .py(7.)
            .gap(S6)
            .child(line)
            .children((open && opens).then(|| diff(p, group_at, &group.lines))),
        picked,
        p,
    )
}

/// One module's diff, drawn by the app's diff lines without line numbers.
fn diff(p: &Palette, group: usize, lines: &[Line]) -> El {
    let mono = TextStyle::new(11.5, REGULAR).mono().lh(11.5 * 1.45);
    col()
        .key(format!("plan-diff-{group}"))
        .w_full()
        .min_w(0.)
        .py(S4)
        .radius(8.)
        .fill(p.sheet_2)
        .border(1., p.rule)
        .border_layout()
        .clip_rounded(8.)
        .children(lines.iter().map(|line| {
            match line {
                Line::Diff(line) => crate::changes::whole(line, p, Vec::new(), false).pl(S8),
                Line::Folded(words) => row()
                    .w_full()
                    .min_w(0.)
                    .pl(S8)
                    .child(
                        el().w(14.)
                            .child(text("\u{2026}").font(mono).color(p.faint_words()).nowrap()),
                    )
                    .child(
                        text(words.clone())
                            .font(mono)
                            .color(p.ink_3)
                            .min_w(0.)
                            .truncate(),
                    ),
                Line::Note(words) => row().w_full().min_w(0.).pl(22.).child(
                    text(*words)
                        .font(TextStyle::new(12., REGULAR).lh(18.))
                        .color(p.ink_3)
                        .min_w(0.)
                        .wrap(),
                ),
            }
        }))
}

/// The band under the list: when the plan applies by itself and what Apply
/// now costs, or what a press came to, with the buttons.
fn band(s: &InWindow, opened: &Opened, name: &str, action: &Apply) -> El {
    let p = &s.palette;
    let agent = s.agent(&opened.agent);
    let working = agent.is_some_and(|agent| agent.state == AgentState::Working);
    // The reply's account of when it applies, or the fleet row's until the
    // reply is in.
    let row_plan = agent.and_then(|agent| s.data.waiting_plan(agent));
    let (applies, cost) = match &opened.read {
        Read::Shown { pending, .. } => (
            pending.applies.as_ref(),
            rules::cost_line(name, pending.tools_change(), rules::provider(pending)),
        ),
        _ => (
            row_plan.and_then(|plan| plan.applies.as_ref()),
            rules::cost_line(name, false, None),
        ),
    };
    let answer = action.answer(name);
    let done = action.button() == rules::CLOSE;
    let pending = match &opened.read {
        Read::Shown { pending, .. } => Some(&**pending),
        Read::Reading | Read::Failed(_) => None,
    };
    // The deadline at which a plan set for the next context reduction
    // applies by itself, from the reply as Prefrontal gives it.
    let by_itself = (*action == Apply::AtNextView)
        .then(|| {
            rules::by_itself(
                pending.and_then(|pending| pending.next_view_at_ms),
                s.fleet_model().now,
                s.zone(),
            )
        })
        .flatten();
    let text_side = if let Some((line, true)) = &answer {
        col()
            .key(ANSWER)
            .grow(1.)
            .min_w(0.)
            .shrink()
            .gap(S2)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .center_y()
                    .child(icon(&icons::CIRCLE_CHECK, 16., p.ok).a11y_hidden())
                    .child(
                        words(line.clone(), scale::TEXT.size, p.ok)
                            .grow(1.)
                            .shrink(),
                    ),
            )
            .children(by_itself.map(|line| {
                // Under the line's words, past the check mark and its gap.
                words(line, scale::TEXT.size, p.ink_3)
                    .key(BY_ITSELF)
                    .pl(16. + S8)
            }))
    } else if let Some((line, false)) = &answer
        && done
    {
        row().key(ANSWER).grow(1.).min_w(0.).shrink().child(
            words(line.clone(), scale::TEXT.size, p.write_failure(line))
                .grow(1.)
                .shrink(),
        )
    } else {
        col()
            .grow(1.)
            .min_w(0.)
            .shrink()
            .gap(S2)
            .children(
                rules::when_line(name, applies, working)
                    .map(|line| words(line, scale::TEXT.size, p.ink_2).key("plan-when")),
            )
            .child(words(cost, scale::TEXT.size, p.ink_3).key("plan-cost"))
            .children(answer.map(|(line, _)| {
                words(line.clone(), scale::TEXT.size, p.write_failure(&line))
                    .key(ANSWER)
                    .pt(S4)
            }))
    };
    let sending = action.sending();
    let weight = if done {
        Weight::Plain
    } else if sending {
        Weight::Preparing
    } else {
        Weight::Primary
    };
    let drawn = {
        let mut held = opened.button.borrow_mut();
        let FootButton { last, revision } = &mut *held;
        let pressed = Pressed {
            opening: opened.opening.clone(),
            action: action.clone(),
        };
        Painted::bind(last, revision, pressed, APPLY)
    };
    let revision = drawn.revision;
    let button = foot_action(s, APPLY, action.button(), weight)
        .bind(|button| {
            button
                .disabled(sending)
                .focusable(!sending)
                .tab_index(BODY_TAB)
                .press_on_return()
                .cursor(if sending {
                    Cursor::Default
                } else {
                    Cursor::Pointer
                })
                .drawn_rect_into(&drawn.rect)
                .on_press(move |s: &mut App, tx: &mut rune::Tx| apply(s, tx, &drawn, true))
        })
        .for_review(
            opening_number(&opened.opening),
            revision,
            None,
            None,
            !sending,
        )
        .into_control();
    let next_view = pending.and_then(|pending| next_view_button(s, opened, pending, action));
    row()
        .key(BAND)
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(S12)
        .gap(S12)
        .center_y()
        .fill(p.paper)
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .child(text_side)
        .child(row().gap(S8).center_y().children(next_view).child(button))
}

/// The button beside Apply now that applies the plan at the runner's next
/// context reduction, while the reply says the runner can. A press acts
/// only for the button as drawn here; while its request is on its way it
/// shows that, and takes no press.
fn next_view_button(s: &App, opened: &Opened, pending: &Pending, action: &Apply) -> Option<El> {
    let label = action.next_view_button(pending)?;
    let opening = opening_number(&format!("{}/next-view", opened.opening));
    let Some(pressed) = NextViewPressed::of(opened, pending, action) else {
        // On its way: drawn, but nothing to press.
        return Some(
            foot_action(s, NEXT_VIEW, label, Weight::Preparing)
                .bind(|button| button.disabled(true).focusable(false))
                .for_review(opening, 0, None, None, false)
                .into_control(),
        );
    };
    let drawn = {
        let mut held = opened.next_button.borrow_mut();
        let FootButton { last, revision } = &mut *held;
        Painted::bind(last, revision, pressed, NEXT_VIEW)
    };
    let revision = drawn.revision;
    Some(
        foot_action(s, NEXT_VIEW, label, Weight::Plain)
            .bind(|button| {
                button
                    .focusable(true)
                    .tab_index(BODY_TAB)
                    .press_on_return()
                    .cursor(Cursor::Pointer)
                    .drawn_rect_into(&drawn.rect)
                    .on_press(move |s: &mut App, tx: &mut rune::Tx| apply_next_view(s, tx, &drawn))
            })
            .for_review(opening, revision, None, None, true)
            .into_control(),
    )
}
