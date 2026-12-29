use std::borrow::Cow;

use alfonso_core::model::Agent;
use alfonso_core::panes::ask_dialog::question_first_line;
use alfonso_core::panes::conversation::{self, Notice, Parties, Quote};
use rune::{
    Color, Cursor, El, GrowthSpec, ScrollSource, ScrollSpec, TextStyle, col, el, row, text,
};
use rune_kit::{ScrollBar as _, markdown::Markdown};

use super::{Edge, LIST, Opened, VIEWPORT, WIDTH, active, step};
use crate::chat::draw::{Tones, urgent_chip};
use crate::dialog::{BODY_TAB, FOOT_HEIGHT, Foot, Frame, Ground, Head, Hint, frame_text};
use crate::icons;
use crate::panes::LINE_HEIGHT;
use crate::state::{App, InWindow};
use crate::ui::scale::{S2, S4, S6, S8, S10, S12};
use crate::ui::tables::id_of;
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, accent, avatar, icon, pressable};

const INSET: f32 = 18.;
const FONT: f32 = 13.;

pub(super) fn surface(s: &InWindow, opened: &Opened, window: [f32; 2]) -> Frame {
    let p = &s.palette;
    let width = WIDTH.min((window[0] - 32.).max(0.));
    let bubble_width = ((width - 2. * INSET) * 0.8).max(0.);
    let own = s.model.agent(&opened.opening.own);
    let other = s.model.agent(&opened.opening.other);
    let title = row()
        .key("conversation-heading")
        .min_w(0.)
        .shrink()
        .gap(9.)
        .center_y()
        .child(party(s, own))
        .child(icon(&icons::ARROW_RIGHT_LEFT, 14., p.ink_4).a11y_hidden())
        .child(party(s, other));
    let mut head = Head::new(s, conversation::TITLE).title_content(title);
    head.subtitle = Some(conversation::TITLE.into());
    head.fill = Some(p.sheet);
    let hints: [Hint; 3] = [
        alfonso_core::history::HISTORY_HINT,
        (&["r"], conversation::REFRESH_HINT),
        (&["↑", "↓"], conversation::MOVE_HINT),
    ];
    let mut foot = Foot::new(hints);
    foot.fill = Some(p.sheet);
    if opened.thread.copies().is_some() {
        foot.hints.push((&["c"], conversation::COPY_HINT));
    }
    for (key, label, earlier) in [
        ("↑", "Earlier message", true),
        ("↓", "Later message", false),
    ] {
        let enabled = opened.thread.position().is_some_and(|i| {
            if earlier {
                i > 0 || opened.thread.has_older()
            } else {
                i + 1 < opened.thread.messages().len() || opened.thread.has_later()
            }
        });
        let hover = p.sheet_3;
        foot.bind_hint(conversation::MOVE_HINT, Some(key), move |chip| {
            arrow(chip, label, earlier, enabled, hover)
        });
    }
    let body = col()
        .w_full()
        .h((window[1] - 48. - head.height(width) - FOOT_HEIGHT).max(0.))
        .min_h(0.)
        .shrink()
        .children(
            opened
                .thread
                .notice()
                .map(|notice| status(s, opened, notice)),
        )
        .child(viewport(s, opened, bubble_width));
    Frame {
        width: WIDTH,
        label: format!("{}: {} and {}", conversation::TITLE, name(own), name(other)),
        ground: Ground::Flat(p.sheet_2),
        focus_surface: true,
        scroll: false,
        head,
        body,
        foot,
    }
}

fn name(agent: Option<&Agent>) -> &str {
    agent.map_or("Fonso", |agent| agent.name.as_str())
}

fn party(s: &App, agent: Option<&Agent>) -> El {
    row()
        .min_w(0.)
        .shrink()
        .gap(S6)
        .center_y()
        .children(agent.map(|agent| avatar(s, agent, 19.)))
        .child(
            frame_text(name(agent), 13., 18., SEMIBOLD, s.palette.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
}

fn status(s: &InWindow, opened: &Opened, notice: Notice<'_>) -> El {
    let detail = |words: &str| markdown(s, words).key("conversation-fallback");
    let words = col()
        .w_full()
        .min_w(0.)
        .px(INSET)
        .py(S12)
        .gap(S8)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .items_start()
                .gap(S8)
                .child(
                    icon(
                        if matches!(notice, Notice::Failed(_)) {
                            &icons::INFO
                        } else {
                            &icons::CLOCK
                        },
                        14.,
                        s.palette.ink_4,
                    )
                    .a11y_hidden(),
                )
                .child(
                    line(notice.words(), 12., REGULAR, s.palette.ink_3)
                        .min_w(0.)
                        .shrink()
                        .wrap()
                        .wrap_anywhere(),
                ),
        )
        .children(
            opened
                .opening
                .fallback
                .as_deref()
                .filter(|_| notice.shows_fallback())
                .map(|words| {
                    col()
                        .w_full()
                        .min_w(0.)
                        .radius(10.)
                        .fill(s.palette.sheet)
                        .padding(S10)
                        .child(detail(words))
                }),
        );
    col()
        .key("conversation-status")
        .w_full()
        .min_w(0.)
        .max_h(170.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .scroll_bar(&s.kit)
        .child(words)
}

fn viewport(s: &InWindow, opened: &Opened, bubble_width: f32) -> El {
    let window = s.id();
    let messages = col()
        .key(LIST)
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            opened.thread.messages().len(),
            84.,
            move |s: &App, index| {
                let id = active(s, window)
                    .and_then(|opened| opened.thread.messages().get(index))
                    .map_or("", |m| m.id.as_str());
                Cow::Borrowed(id)
            },
            move |s: &App, index| {
                // Rune builds the rows in sight later, handing each the app.
                let s = &InWindow::new(s, window);
                active(s, window).map_or_else(el, |opened| message(s, opened, index, bubble_width))
            },
        )
        .virtual_overscan(0.35, 0.2);
    // While paging forward, keep the reader at the boundary they just reached
    // so they can read the replies that arrive below it in order.
    let scroll = if opened.picture || opened.thread.at_newest() {
        ScrollSpec::stick_bottom()
    } else {
        ScrollSpec::default()
    };
    let view = col()
        .key(VIEWPORT)
        .role("list")
        .label("Messages")
        .w_full()
        .grow(1.)
        .shrink()
        .min_h(0.)
        .scroll(scroll)
        .child(messages);
    let older = opened.thread.has_older();
    let later = opened.thread.has_later();
    let view = if older || later {
        let reached_edge = opened.reached_edge.clone();
        let wake = s.poll_waker();
        view.on_scroll_offset(move |at| {
            // Landing at the anchor or resizing must not request another page.
            if !matches!(at.source, ScrollSource::Direct | ScrollSource::Momentum) {
                return;
            }
            let edge = if older && at.offset[1] <= 0.5 {
                Some(Edge::Top)
            } else if later && at.max[1] - at.offset[1] <= 0.5 {
                Some(Edge::Bottom)
            } else {
                None
            };
            if let Some(edge) = edge
                && reached_edge.replace(Some(edge)).is_none()
                && let Some(wake) = &wake
            {
                wake();
            }
        })
    } else {
        view
    };
    view.scroll_bar(&s.kit)
}

fn message(s: &InWindow, opened: &Opened, index: usize, bubble_width: f32) -> El {
    let p = &s.palette;
    let own = s.model.agent(&opened.opening.own);
    let other = s.model.agent(&opened.opening.other);
    let parties = Parties {
        own_id: &opened.opening.own,
        own: name(own),
        other: name(other),
    };
    let message = opened.thread.row(index, &parties, s.model.now, s.zone());
    let speaker = if message.own_side { own } else { other };
    let wake = opened
        .opening
        .woke
        .as_ref()
        .filter(|_| opened.thread.is_card_message(&message.message.id));
    let time = line(message.time, 10., REGULAR, p.ink_3);
    let time = if message.urgent {
        row()
            .h(10. * LINE_HEIGHT)
            .gap(5.)
            .center_y()
            .child(
                urgent_chip(&Tones::of(p))
                    .key("conversation-urgency")
                    .a11y_hidden(),
            )
            .child(time)
    } else {
        time
    };
    let bubble = col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .px(S10)
        .py(7.)
        .radius(13.)
        // The message the keyboard picked shows by a darker ground, not an
        // outline.
        .fill(if message.ringed {
            p.picked_reply_bubble(accent(speaker, p))
        } else {
            p.reply_bubble(accent(speaker, p))
        })
        .children(message.quote.map(|quote| quoted(s, &parties, quote)))
        .child(markdown(s, &message.message.body))
        .child(time.self_end());
    let bubble = col()
        .key(if message.ringed {
            "conversation-ring"
        } else {
            "conversation-bubble"
        })
        .w_full()
        .min_w(0.)
        .child(bubble);
    let bubble = col()
        .max_w(bubble_width)
        .w_full()
        .min_w(0.)
        .shrink()
        .gap(S2)
        .children(wake.map(|woke| {
            row()
                .min_w(0.)
                .gap(5.)
                .center_y()
                .px(3.)
                .child(icon(&icons::BELL, 12., p.ink_2).a11y_hidden())
                .child(
                    line(woke.words(), 11., MEDIUM, p.ink_2)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
        }))
        .child(bubble);
    let portrait = match speaker {
        Some(speaker) => avatar(s, speaker, 18.).mt(if wake.is_some() { 23. } else { 9. }),
        None => el().size(18., 18.),
    }
    .a11y_hidden();
    let bubble_row = row().w_full().min_w(0.).items_start().gap(7.);
    let bubble_row = if message.own_side {
        bubble_row.justify_end().child(bubble).child(portrait)
    } else {
        bubble_row.child(portrait).child(bubble)
    };
    // Keep the space above the shortcuts with the last row, so revealing
    // it with the keyboard leaves the same gap as scrolling to the end.
    let last = opened.thread.at_newest() && index + 1 == opened.thread.messages().len();
    col()
        .key("conversation-message")
        .role("listitem")
        .label(message.label)
        .w_full()
        .min_w(0.)
        .px(INSET)
        .pt(S4)
        .pb(if last { S12 } else { S4 })
        .gap(S8)
        .children(message.day_line.map(|words| day_line(s, words)))
        .child(bubble_row)
}

fn day_line(s: &App, day: String) -> El {
    let p = &s.palette;
    let rule = || el().grow(1.).h(1.).fill(p.rule);
    row()
        .w_full()
        .center_y()
        .gap(S10)
        .py(3.)
        .child(rule())
        .child(line(day, 11., REGULAR, p.ink_3))
        .child(rule())
}

fn quoted(s: &App, parties: &Parties<'_>, quote: Quote<'_>) -> El {
    let caption = match quote {
        Quote::Held(message) => {
            let (from, to) = if message.from_agent_id == parties.own_id {
                (parties.own, parties.other)
            } else {
                (parties.other, parties.own)
            };
            // A reply previews the quoted words without building another bubble.
            let first = question_first_line(message.body.trim_start());
            format!("{from} → {to}: {first}")
        }
        Quote::Earlier => conversation::EARLIER_REPLY.into(),
    };
    col()
        .w_full()
        .min_w(0.)
        .border_sides([0., 0., 0., 2.], s.palette.rule_2)
        .border_layout()
        .pl(S8)
        .child(
            line(caption, 12., REGULAR, s.palette.ink_3)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
}

fn markdown(s: &InWindow, words: &str) -> El {
    let window = s.id();
    let style = crate::ui::markdown_fonts(
        crate::ui::markdown_style(s),
        TextStyle::new(FONT, REGULAR).lh(FONT * LINE_HEIGHT),
    );
    crate::ui::tables::with_tables(
        s,
        words,
        || id_of(words),
        style,
        |style| {
            Markdown::new(words.to_owned())
                .html_as_text(true)
                .style(style)
                .link_menu(false)
                .tasks_read_only()
                .wrap_anywhere(true)
                .selectable(!s.windows.get(window).gate.looks_only())
        },
    )
    .w_full()
    .min_w(0.)
}

fn arrow(chip: El, label: &'static str, earlier: bool, enabled: bool, hover: Color) -> El {
    let control = chip
        .key(if earlier {
            "conversation-up"
        } else {
            "conversation-down"
        })
        .hover(hover)
        .role("button")
        .label(label)
        .focusable(enabled)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .disabled(!enabled)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        });
    pressable(control, move |s, tx| step(s, earlier, tx))
}

fn line(words: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(words.into())
        .font(TextStyle::new(size, weight).lh(size * LINE_HEIGHT))
        .color(color)
        .nowrap()
}
