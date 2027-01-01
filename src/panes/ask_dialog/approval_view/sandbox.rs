//! Draws a command as reviewable text, without interpreting it as shell code.

use alfonso_core::model::left_phrase;
use alfonso_core::panes::approval_key::{CardStage, Line};
use alfonso_core::panes::ask_dialog::{
    self as rules,
    answer::Armed,
    approval::{self, sandbox, sheet},
};
use alfonso_core::wire::consent::{Card, sandbox_escape as escape};
use escape::{Choice, CodeLine, Mark};
use rune::text::Span;
use rune::{Direction, El, TextStyle, col, row};

use super::{
    BODY, INSET, RADIUS, SMALL, Target, answer_words, caption, card, header, number, send, surface,
    words,
};
use crate::icons;
use crate::panes::ask_dialog::sight::{self, COMMAND_LINE};
use crate::panes::ask_dialog::{Opened, SERIF, parts};
use crate::state::{App, InWindow};
use crate::ui::scale::{CLEAR, S4, S6, S8, S10, S12};
use crate::ui::tick::{MARK, tick_box};
use crate::ui::{REGULAR, SEMIBOLD, icon};

const CODE: TextStyle = TextStyle::new(12., REGULAR).lh(COMMAND_LINE).mono();

/// What stands under the command: the note the card was served with, the one on
/// what in it looks alike, and the rest of the card.
const NOTE: &str = "sandbox-command-note";
const AFTER: &str = "sandbox-after";
const LOOKALIKES: &str = "sandbox-lookalikes";

/// The key the box for the project's other worktrees is drawn under.
const SANDBOX_WORKTREES: &str = "sandbox-worktrees";

/// Where the keyboard reaches the answer at `row`: in the order drawn,
/// leaving a place after each for what goes with it.
fn answer_tab(row: usize) -> i32 {
    100 + 2 * row as i32
}

pub(super) fn draw(
    s: &InWindow,
    opened: &Opened,
    window: [f32; 2],
    record: &Card,
    gone: bool,
) -> crate::dialog::Drawing {
    let details = record.sandbox_escape.as_ref().expect("command card");
    let p = &s.palette;
    let clock = opened.card_clock(s);
    let now = opened.card_now(s);
    let gone = gone && !opened.change.waits();
    let pending = !gone && opened.exchange.over.is_none() && record.state == "pending";
    let may_allow = opened.sandbox_may_allow;
    let target = opened.paired_target.borrow();
    let stage = target.as_ref().map(|there| there.stage);
    let setup = target.as_ref().filter(|there| {
        matches!(
            there.stage,
            CardStage::NotSetUp | CardStage::Typed | CardStage::SettingUp
        )
    });
    let ready = matches!(stage, None | Some(CardStage::Ready | CardStage::Waiting));
    let check_required = sandbox::needs_check(
        target.is_some(),
        s.data.module_names.command_card_presence(),
        record.require_presence,
    );
    let offers = |choice: Choice| {
        pending
            && escape::offers(record, choice, may_allow, now)
            && (!choice.grants() || ready || (choice == Choice::RunOnce && setup.is_some()))
    };
    let run = offers(Choice::RunOnce);
    let decline = offers(Choice::Decline);
    let sending = |choice: Choice| {
        opened.exchange.sending
            && opened.approval_sending.is_some_and(|(row, round)| {
                Some(row) == details.position(choice) && (choice.grants() || round == record.round)
            })
    };
    // Who asks, in the words every approval's head, its row in the
    // Approvals list and its notification use.
    let computer = super::shown_computer(s, opened);
    let agent = record
        .agent
        .as_deref()
        .and_then(|agent| s.model.agent(agent));
    let name = agent.map(|agent| agent.name.as_str());
    let asker = approval::who_asks(Some(record), name, computer.as_deref()).map_or_else(
        || approval::NO_ASKER.to_owned(),
        |who| rules::asker_line(&who, false),
    );
    let deadline = record
        .expires_at
        .map(|at| (left_phrase(at, now), at.saturating_sub(now) <= 60_000));
    let head = header(s, &asker, deadline.as_ref(), agent, &icons::USER);
    let recording = super::spoken::Scope::begin(s, opened, escape::TITLE, &asker);
    // What follows the command, whose height says how much of the command
    // itself is still below the edge.
    let after = || {
        col()
            .key(AFTER)
            .w_full()
            .min_w(0.)
            .gap(S12)
            // Why the Fonso wants it is what the person decides by, so it comes
            // before the paths, which can run below the edge.
            .children((!details.reason.0.is_empty()).then(|| {
                col()
                    .min_w(0.)
                    .gap(CLEAR)
                    .child(caption(s, "Fonso’s words"))
                    .child(card(marked(s, &details.reason, BODY, false), p))
            }))
            .children(details.always.as_ref().map(|always| {
                card(
                    col()
                        .key("sandbox-always-programs")
                        .min_w(0.)
                        .gap(S6)
                        .child(labeled(s, "Project", &always.project))
                        .child(listed(s, "Programs", &always.programs)),
                    p,
                )
            }))
            .children(
                details
                    .background
                    .then(|| words(s, "Keeps running after you answer.", SMALL, p.ink_2).px(S4)),
            )
            .children(
                record
                    .expires_at
                    .and_then(|at| s.zone().at(clock.our_time(at)))
                    .map(|at| {
                        let line = format!("Expires at {}.", at.format("%H:%M"));
                        super::spoken::expiry(&line);
                        row()
                            .key("sandbox-expiry")
                            .min_w(0.)
                            .shrink()
                            .gap(S6)
                            .px(S4)
                            .center_y()
                            .child(icon(&icons::CLOCK, 13., p.ink_3))
                            .child(super::spoken::without(|| words(s, &line, SMALL, p.ink_2)))
                    }),
            )
            .children(
                (decline && !details.faithful())
                    .then(|| words(s, escape::CANNOT_SHOW, SMALL, p.ink_2).px(S4)),
            )
    };
    let lookalikes = details.lookalikes(run);
    if let Some([_, height]) = rune::memo::layout_size(AFTER) {
        let notes: f32 = [
            details.note.as_ref().map(|_| NOTE),
            lookalikes.map(|_| LOOKALIKES),
        ]
        .into_iter()
        .flatten()
        .filter_map(rune::memo::layout_size)
        .map(|[_, height]| CLEAR + height)
        .sum();
        // The command's box ends with its padding and its border.
        opened
            .sight
            .command_ends(S12 + 1. + notes + S12 + height + INSET);
    }
    let body = col()
        .key("approval-sections")
        .w_full()
        .min_w(0.)
        .px(INSET)
        .pb(INSET)
        .gap(S12)
        .child(
            col()
                .key("approval-question")
                .min_w(0.)
                .px(S4)
                .pb(S4)
                .gap(S6)
                .child(
                    words(
                        s,
                        escape::TITLE,
                        TextStyle::new(22., SEMIBOLD).lh(28.).family(SERIF),
                        p.ink,
                    )
                    .key("approval-prompt")
                    .role("heading")
                    .label_static(escape::TITLE),
                )
                .child({
                    super::spoken::warning(details.warning);
                    super::spoken::without(|| words(s, details.warning, BODY, p.ink_2))
                        .key("sandbox-warning")
                }),
        )
        .child(card(
            col()
                .min_w(0.)
                .gap(S6)
                .child(labeled(s, "Folder", &details.folder))
                .child(labeled(s, "Shell", &details.shell)),
            p,
        ))
        .child(
            // The caption, and the notes under the command, keep clear of
            // the command's box.
            col()
                .min_w(0.)
                .gap(CLEAR)
                .child(
                    super::spoken::without(|| caption(s, "Command")).key("sandbox-command-caption"),
                )
                .child(command(s, &details.command))
                .children(details.note.as_ref().map(|note| {
                    super::spoken::warning(note);
                    super::spoken::without(|| words(s, note, SMALL, p.ink_2))
                        .px(S4)
                        .key(NOTE)
                }))
                .children(lookalikes.map(|note| {
                    super::spoken::warning(note);
                    super::spoken::without(|| words(s, note, SMALL, p.ink_2))
                        .px(S4)
                        .key(LOOKALIKES)
                })),
        )
        .child(after());
    let silence = record
        .no_answer
        .as_deref()
        .unwrap_or("If you don’t answer: Don’t run");
    let description = recording.finish(s, opened, deadline.as_ref(), Some(silence));

    let guidance = target
        .as_ref()
        .and_then(|t| t.face.notice.as_ref())
        .filter(|_| pending);
    // What the paired computer's card says of itself stays as long as its
    // state does. What became of the last press comes and goes.
    let standing = guidance.map(|(words, _)| words.as_str());
    let passing = if matches!(guidance, Some((_, Line::Summary))) {
        None
    } else if opened.approval_recheck.is_some() {
        Some(sheet::SENDING)
    } else {
        opened
            .exchange
            .over
            .as_deref()
            .or(opened.exchange.failure.as_deref())
    };
    let notice = passing.or(standing);
    let check_notice = if check_required
        && details
            .choices()
            .iter()
            .any(|choice| choice.grants() && offers(*choice) && sending(*choice))
    {
        Some(sandbox::computer_check())
    } else {
        notice.filter(|text| *text == sandbox::DID_NOT_CONFIRM)
    };
    let status = |notice| {
        words(s, notice, SMALL, p.ink_2)
            .key("approval-status")
            .px(S4)
            .role("status")
    };
    // The line below the answers that says what the check is waiting for has
    // its room from the start, so that the answers stay under the pointer
    // while the check runs. What came of it takes the same place.
    let may_wait = check_required
        && setup.is_none()
        && details
            .choices()
            .iter()
            .any(|choice| choice.grants() && offers(*choice));
    let check_slot = may_wait.then(|| {
        col()
            .key("approval-computer-check")
            .w_full()
            .min_w(0.)
            .child(match check_notice.or(passing) {
                Some(line) => status(line),
                None => words(s, sandbox::computer_check(), SMALL, p.ink_2)
                    .px(S4)
                    .opacity(0.)
                    .a11y_hidden(),
            })
    });
    let below = if may_wait {
        standing
    } else {
        check_notice.or(notice)
    };
    let foot = super::sections::divide(super::sections::footer_shell(), p)
        .children((run || decline).then(|| caption(s, sheet::YOUR_ANSWER)))
        .child(
            col()
                .key("command-choices")
                .w_full()
                .min_w(0.)
                .gap(S6)
                .children(
                    details
                        .choices()
                        .iter()
                        .enumerate()
                        .filter(|(_, choice)| offers(**choice))
                        .map(|(row, &choice)| {
                            let check = sandbox::check_badge(choice, ready, check_required);
                            let setup = setup.filter(|_| choice.grants());
                            // A step that sets approvals up allows nothing yet.
                            let unread = choice.grants()
                                && setup.is_none()
                                && !sending(choice)
                                && opened.sight.waits();
                            if unread {
                                opened.sight.waits_at(row);
                            }
                            let button = answer(
                                s,
                                opened,
                                row,
                                choice,
                                sending(choice),
                                check,
                                setup,
                                unread,
                            );
                            if choice == Choice::Always {
                                always_answer(s, opened, details, row, button)
                            } else {
                                button
                            }
                        }),
                ),
        )
        .children((pending && !may_allow).then(|| {
            words(s, escape::NOT_HERE, SMALL, p.danger)
                .key("sandbox-not-here")
                .px(S4)
                .role("status")
        }))
        .child(super::sections::silence_line(s, silence))
        .children(check_slot)
        .children(below.map(status));
    surface(
        s,
        opened,
        window,
        ([head, body, foot], description),
        600.,
        escape::TITLE,
        p.paper,
    )
}

fn labeled(s: &App, name: &str, value: &CodeLine) -> El {
    listed(s, name, std::slice::from_ref(value))
}

/// A name over its paths, one per line and never shortened: a path too
/// long for the line wraps.
fn listed(s: &App, name: &str, values: &[CodeLine]) -> El {
    let value = values.iter().map(code_words).collect::<Vec<_>>().join("; ");
    super::spoken::fact(name, &value);
    super::spoken::without(|| {
        col()
            .key(format!("sandbox-fact-{name}"))
            .min_w(0.)
            .gap(1.)
            .child(words(s, name, SMALL, s.palette.ink_3))
            .children(values.iter().map(|value| marked(s, value, CODE, true)))
    })
}

fn code_words(line: &CodeLine) -> String {
    line.0.iter().map(|token| token.text.as_str()).collect()
}

fn command(s: &App, lines: &[CodeLine]) -> El {
    let command = lines.iter().map(code_words).collect::<Vec<_>>().join("\n");
    super::spoken::fact("Command", &command);
    let gutter = (lines.len().to_string().len() as f32 * 8.).max(8.);
    super::spoken::without(|| {
        card(
            col()
                .key("sandbox-command")
                .min_w(0.)
                .children(lines.iter().enumerate().map(|(index, line)| {
                    row()
                        .key(format!("sandbox-line-{index}"))
                        .w_full()
                        .min_w(0.)
                        .gap(S10)
                        .items_start()
                        .child(
                            words(s, &(index + 1).to_string(), CODE, s.palette.faint_words())
                                .w(gutter),
                        )
                        .child(marked(s, line, CODE, true).grow(1.))
                })),
            &s.palette,
        )
    })
}

fn marked(s: &App, line: &CodeLine, style: TextStyle, code: bool) -> El {
    let p = &s.palette;
    let mut text = String::new();
    // Shell text keeps its original order, even when a right-to-left word
    // is next to punctuation. The display's controls must not be copied.
    let order = code && line.has(Mark::Underline);
    if order {
        text.push('\u{202d}');
    }
    let mut spans = Vec::new();
    let mut column = 0;
    for token in &line.0 {
        let start = text.len();
        text.push_str(&token.text);
        let span = Span::new(start, text.len());
        match token.mark {
            Mark::Plain => {}
            Mark::Underline => spans.push(span.underline(p.warn)),
            Mark::CodePoint => spans.push(span.color(p.danger)),
            Mark::TrailingSpace | Mark::Tab => spans.push(span.color(p.ink_3)),
        }
        if token.mark == Mark::Tab {
            let advance = 8 - column % 8;
            text.extend(std::iter::repeat_n(' ', advance - 1));
            column += advance;
        } else {
            column += if token.mark == Mark::CodePoint {
                token.text.chars().count()
            } else {
                1
            };
        }
    }
    if order {
        let end = text.len();
        text.push('\u{202c}');
        return words(s, &text, style, p.ink)
            .dir(Direction::Ltr)
            .spans(spans)
            .uncopied(0..3)
            .uncopied(end..text.len());
    }
    words(s, &text, style, p.ink).spans(spans)
}

/// The third answer's button, what it allows in red under it, and, when the
/// project has other worktrees, the box that extends it to them. `row` is
/// where the answer stands among the card's answers.
fn always_answer(
    s: &InWindow,
    opened: &Opened,
    details: &escape::SandboxEscape,
    row: usize,
    button: El,
) -> El {
    let p = &s.palette;
    col()
        .min_w(0.)
        .gap(S6)
        .child(button)
        .child(words(s, escape::ALWAYS_WARNING, SMALL, p.danger).px(S4))
        .children(
            details
                .always
                .as_ref()
                .filter(|_| details.has_worktrees())
                .map(|always| {
                    col()
                        .min_w(0.)
                        .gap(S4)
                        .px(S4)
                        .child(worktrees_box(s, row, opened.sandbox_worktrees))
                        .child(
                            col().min_w(0.).pl(MARK + S8).children(
                                always
                                    .worktrees
                                    .iter()
                                    .map(|tree| marked(s, tree, CODE, true)),
                            ),
                        )
                }),
        )
}

/// The box for the project's other worktrees: a press, or Space while it
/// holds the keyboard, ticks or unticks it. It sends nothing itself. The
/// keyboard reaches it right after the answer it goes with, at `row_at`.
fn worktrees_box(s: &InWindow, row_at: usize, ticked: bool) -> El {
    let p = &s.palette;
    let enabled = send::can_act(s, s.id());
    let which = s.id();
    let control = row()
        .key(SANDBOX_WORKTREES)
        .role("checkbox")
        .label_static(escape::OTHER_WORKTREES)
        .checked(ticked)
        .focusable(enabled)
        .disabled(!enabled)
        .keyboard_focus_only()
        .tab_index(answer_tab(row_at) + 1)
        .min_w(0.)
        .gap(S8)
        .center_y()
        .cursor(crate::ui::hand_if(enabled))
        .child(tick_box(p, ticked, true))
        .child(answer_words(s, escape::OTHER_WORKTREES, BODY, p.ink));
    if enabled {
        control.on_press(move |s: &mut App| send::sandbox_worktrees_toggled(s, which))
    } else {
        control.opacity(0.4)
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "how the row stands, each part named once"
)]
fn answer(
    s: &InWindow,
    opened: &Opened,
    index: usize,
    choice: Choice,
    sending: bool,
    check: Option<&'static str>,
    setup: Option<&Target>,
    unread: bool,
) -> El {
    let p = &s.palette;
    let grant = choice.grants();
    let decline = (!grant)
        .then(|| send::draw_decline(s, opened, choice.id()))
        .flatten();
    let decline_check = decline.is_none();
    let can_act = send::can_act(s, s.id());
    let checking = setup.is_some_and(|t| t.stage == CardStage::SettingUp);
    let enabled = !unread && can_act && !checking;
    let label = if let Some(button) = setup.and_then(|t| t.face.button.as_deref()) {
        button
    } else if sending && check.is_some() {
        sandbox::CONFIRM
    } else if sending {
        sheet::SENDING
    } else {
        choice.label()
    };
    let key = rules::option_number(index);
    let ink = if grant { p.ink } else { p.danger };
    let readied = grant
        && enabled
        && !sending
        && opened
            .current_arm()
            .is_some_and(|(what, _)| what == Armed::Option(index));
    // The check the press runs is said with the answer, before its key.
    let spoken = match check.filter(|_| !sending) {
        Some(check) => format!(
            "{label}, {}, {key}",
            alfonso_core::panes::computer_check::badge_spoken(check)
        ),
        None if readied => format!("{label}, {}, {key}", rules::PRESS_AGAIN_TO_ALLOW),
        None => format!("{label}, {key}"),
    };
    let button = row()
        .key(send::option_key(index))
        .role("button")
        .label(spoken.clone())
        .focusable(enabled || checking)
        // Return on the focused answer answers as its number key does.
        .press_on_return()
        .disabled(!enabled && !checking)
        .tab_index(answer_tab(index))
        .w_full()
        .min_w(0.)
        .min_h(if grant { 51. } else { 40. })
        .center_y()
        .gap(S10)
        .px(INSET)
        .py(S8)
        .radius(RADIUS)
        .fill(p.sheet)
        .border(
            1.,
            if readied {
                p.picked_rule_strong
            } else {
                p.rule
            },
        )
        .border_layout()
        .hover_border(if readied {
            p.picked_rule_strong
        } else {
            p.rule_2
        })
        .cursor(crate::ui::hand_if(enabled))
        .child(if sending {
            icon(&super::sections::SENDING_RING, 16., p.ink_2)
        } else if grant {
            icon(
                &icons::SHIELD_CHECK,
                16.,
                if readied { p.picked_mark } else { p.ink_2 },
            )
        } else {
            icon(&icons::CIRCLE_X, 16., ink)
        })
        .child(
            answer_words(s, label, TextStyle::new(13., SEMIBOLD).lh(18.), ink)
                .grow(1.)
                .key(format!("ask-option-{index}-label")),
        )
        .children(check.filter(|_| !sending).map(|check| {
            super::sections::check_badge(check, p).key(format!("ask-option-{index}-check"))
        }))
        .children((enabled || checking).then(|| number(key, p)))
        .children(
            readied.then(|| parts::readied_edge(index, rules::PRESS_AGAIN_TO_ALLOW, false, p)),
        )
        .on_press(move |s: &mut App, tx: &mut rune::Tx| {
            send::option_clicked_as_drawn(s, index, decline.as_ref(), tx)
        });
    let button = if enabled && !sending && !grant && decline_check {
        button.description(send::DECLINE_CHECK_SPOKEN)
    } else {
        button
    };
    if checking {
        let opening = opened.serial;
        crate::ui::action::dim_waiting(button).on_mount(move |s: &mut App, tx| {
            let Some(opened) =
                send::waiting(s, tx.window_key()).filter(|opened| opened.serial == opening)
            else {
                return;
            };
            let Some((_, previous)) = opened.command_setup_focus.take_if(|(at, _)| *at == index)
            else {
                return;
            };
            // Renewal still cancels old pointer presses. The dialog surface
            // is the fallback when the old row is removed, not another choice.
            if matches!(tx.focused(), None | Some(crate::dialog::SURFACE))
                || tx.focused_path() == previous.as_deref()
            {
                crate::ui::focus_when_shown(tx, send::option_key(index));
            }
        })
    } else if enabled || sending {
        if setup.is_some() {
            button.focus_on_press()
        } else {
            button
        }
    } else if unread && can_act {
        sight::quiet(button, &spoken).opacity(0.4)
    } else {
        button.opacity(0.4)
    }
}
