//! The assistant's cards, transcript and local message box.

use std::borrow::Cow;

use alfonso_core::gate::Operation;
use alfonso_core::panes::doctor::talk::{Control, Entry};
use alfonso_core::panes::doctor::{TALK, talk::Column};
use rune::{Color, Cursor, El, GrowthSpec, ScrollSpec, TextStyle, Tx, col, el, row, text};

use crate::icons;
use crate::panes::LINE_HEIGHT;
use crate::shown::Shown;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{CONTROL_REGULAR, RADIUS_CARD, RADIUS_CONTROL, S6, S8, S10, S12, S16};
use crate::ui::{MEDIUM, REGULAR, icon, pressable};

mod cards;
mod fields;
#[cfg(any(feature = "tooling", test))]
pub(crate) mod scenes;
#[cfg(test)]
mod tests;

pub(super) use fields::Fields;
pub(crate) use fields::poll;
pub(super) use fields::radio_key;

pub(super) const VIEWPORT: &str = "doctor-talk-scroll";
pub(super) const MESSAGE: &str = "doctor-talk-message";
const ROWS: &str = "doctor-talk-rows";

pub(super) fn column(s: &InWindow, opened: &super::Opened, width: f32) -> El {
    let heading = super::findings::heading(s, TALK);
    let surface = col()
        .key("doctor-talk")
        .w(width)
        .shrink()
        .min_w(0.)
        .min_h(0.)
        .px(super::INSET)
        .py(S16)
        .fill(s.palette.sheet_2);
    let Some(talk) = s.data.doctor_talk.as_ref().filter(|talk| talk.show_box) else {
        return surface.child(heading);
    };
    let caption = row()
        .w_full()
        .min_w(0.)
        .shrink()
        .center_y()
        .gap(S8)
        .child(heading)
        .child(el().grow(1.))
        .children(talk.caption.as_deref().map(|caption| {
            text(caption)
                .font(face(11., REGULAR))
                .color(s.palette.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
        }));
    surface
        .gap(S12)
        .child(caption)
        .child(transcript(s, talk, width - 2. * super::INSET))
        .children(fields::suggestion_chips(s, opened, talk))
        .child(fields::composer(s, &opened.talk, talk))
}

fn transcript(s: &InWindow, talk: &Column, width: f32) -> El {
    let window = s.id();
    let rows = col()
        .key(ROWS)
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            talk.entries.len(),
            52.,
            |_: &App, i| Cow::Owned(row_key(i)),
            move |s: &App, i| {
                // Rune builds the rows in sight later, handing each the app.
                let s = &InWindow::new(s, window);
                let Some(entry) = Shown::peek(&s.data.doctor_talk)
                    .as_ref()
                    .and_then(|talk| talk.entries.get(i))
                else {
                    return el();
                };
                let content = match entry {
                    Entry::Card(card) => cards::draw(s, card),
                    // The whole transcript changes while a reply streams. Only a
                    // row whose own words changed needs to build its children.
                    other => {
                        let key = format!("doctor-talk-content-{i}");
                        rune::memo::region_with(
                            key.clone(),
                            (
                                s.doctor_check.agent.identity(),
                                width.to_bits(),
                                entry_stamp(other),
                            ),
                            || entry_row(s, other, width, &key).key(key.clone()),
                        )
                    }
                };
                col().w_full().min_w(0.).pb(S12).child(content)
            },
        )
        .virtual_rows_version(Shown::version(&s.data.doctor_talk))
        .virtual_overscan(0.35, 0.2);
    col()
        .key(VIEWPORT)
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .grow(1.)
        .shrink()
        .role("list")
        .label("The talk")
        .scroll(ScrollSpec::stick_bottom())
        .child(rows)
}

pub(super) fn row_key(i: usize) -> String {
    format!("doctor-talk-row-{i}")
}

fn entry_stamp(entry: &Entry) -> (u8, &str, &'static str) {
    match entry {
        Entry::Question(words) => (0, words, ""),
        Entry::Text { markdown, writing } => (1 + u8::from(*writing), markdown, ""),
        Entry::Command { command, ending } => (3, command, ending.words()),
        Entry::Error(words) => (4, words, ""),
        Entry::Card(_) => unreachable!(),
    }
}

fn entry_row(s: &App, entry: &Entry, width: f32, key: &str) -> El {
    let p = &s.palette;
    #[cfg(test)]
    tests::count_row(entry);
    let content = match entry {
        Entry::Question(words) => row().w_full().justify_end().child(
            col()
                .max_w(width * 0.86)
                .min_w(0.)
                .shrink()
                .px(14.)
                .py(S8)
                .radius(16.)
                .fill(p.bubble)
                .child(plain(words, 13., REGULAR, p.ink).a11y_hidden()),
        ),
        Entry::Text { markdown, .. } => {
            let id = || key.to_owned();
            let face = face(13., REGULAR);
            crate::ui::markdown_reply(s, markdown.clone(), id, face, |s, href, tx| {
                crate::panes::document::open_link(s, href, Default::default(), None, tx)
            })
            .w_full()
            .min_w(0.)
        }
        Entry::Command { command, ending } => row()
            .w_full()
            .min_w(0.)
            .shrink()
            .center_y()
            .gap(S8)
            .px(S10)
            .py(S6)
            .radius(RADIUS_CARD)
            .border(1., p.rule)
            .border_layout()
            .child(icon(&icons::TERMINAL, 14., p.ink_3).a11y_hidden())
            .child(
                text(command)
                    .font(face(11., REGULAR).mono())
                    .color(p.ink_2)
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .nowrap()
                    .truncate_middle()
                    .a11y_hidden(),
            )
            .child(
                text(ending.words())
                    .font(face(12., REGULAR))
                    .color(
                        if *ending == alfonso_core::panes::doctor::talk::Ending::Confirming {
                            p.page_warning
                        } else {
                            p.ink_3
                        },
                    )
                    .a11y_hidden(),
            ),
        Entry::Error(words) => plain(words, 12., REGULAR, p.danger).a11y_hidden(),
        Entry::Card(_) => unreachable!(),
    };
    col()
        .w_full()
        .min_w(0.)
        .role("listitem")
        .label(entry.spoken())
        .child(content)
}

pub(super) fn key_for(control: Control) -> String {
    match control {
        Control::Provider(i) => format!("doctor-talk-provider-{i}"),
        Control::Suggestion(i) => format!("doctor-talk-suggestion-{i}"),
        other => match other {
            Control::Setup => "doctor-talk-setup",
            Control::Copy => "doctor-talk-copy",
            Control::Key => "doctor-talk-key",
            Control::UseKey => "doctor-talk-use-key",
            Control::Start => "doctor-talk-start",
            Control::Decline => "doctor-talk-decline",
            Control::Preview => "doctor-talk-preview",
            Control::Restart => "doctor-talk-restart",
            Control::Message => MESSAGE,
            Control::Send => "doctor-talk-send",
            Control::Stop => "doctor-talk-stop",
            _ => unreachable!(),
        }
        .into(),
    }
}

pub(super) fn stops(s: &App, opened: &super::Opened) -> Vec<super::Control> {
    let Some(talk) = s.data.doctor_talk.as_ref() else {
        return Vec::new();
    };
    let count = fields::suggestions(s, opened, talk).len();
    talk.controls(count, &opened.talk.message.text)
        .into_iter()
        .filter_map(|control| {
            if control == Control::UseKey && !fields::key_enabled(talk, &opened.talk) {
                return None;
            }
            let key = match control {
                Control::Provider(_) => key_for(Control::Provider(
                    fields::picked(talk, &opened.talk).unwrap_or(0),
                )),
                _ => key_for(control),
            };
            Some(super::Control {
                key,
                row: match control {
                    Control::Suggestion(_) | Control::Message | Control::Send | Control::Stop => {
                        None
                    }
                    _ => Some(row_key(talk.entries.len() - 1)),
                },
                viewport: VIEWPORT,
            })
        })
        .collect()
}

pub(super) fn local_press(s: &mut App, control: Control, choice: &str, tx: &Tx) -> bool {
    let kind = match control {
        Control::Copy => "doctor.copy_command",
        Control::Provider(_) => "doctor.choose_provider",
        Control::Preview => "doctor.preview",
        Control::Restart => "doctor.restart_talk",
        Control::Suggestion(_) => "doctor.fill_question",
        _ => unreachable!("only local actions use this operation"),
    };
    s.allows(
        &key_for(control),
        &Operation {
            kind,
            target: s.doctor_check.agent.identity(),
            choice: choice.into(),
        },
        tx,
    )
}

fn face(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).lh(size * LINE_HEIGHT)
}

fn plain(words: impl Into<String>, size: f32, weight: f32, ink: Color) -> El {
    text(words.into())
        .font(face(size, weight))
        .color(ink)
        .min_w(0.)
        .shrink()
        .wrap_anywhere()
}

#[derive(Clone, Copy)]
enum Style {
    Main,
    Quiet,
    Link,
    Pill,
    Radio(bool),
}

fn button(s: &App, control: Control, words: &str, style: Style, off: Option<&str>) -> El {
    let p = &s.palette;
    let spoken = if let Some(reason) = off {
        format!("{words}: {reason}")
    } else if control == Control::Copy {
        control.spoken().into()
    } else {
        words.into()
    };
    // The talk's commands share the Ask dialog's button style; its links,
    // chips and choices keep their own.
    if let Style::Main | Style::Quiet = style {
        let weight = if matches!(style, Style::Main) {
            Weight::Primary
        } else {
            Weight::Plain
        };
        // The key's Use key stands beside its field; every other command
        // ends a card.
        let size = if control == Control::UseKey {
            Size::Compact
        } else {
            Size::Form
        };
        return action::button(p, words, weight, size, off.is_none())
            .key(key_for(control))
            .label(spoken)
            .min_w(0.)
            .shrink();
    }
    let ink = if off.is_some() {
        p.faint_words()
    } else {
        match style {
            Style::Link => p.link_ink,
            Style::Pill => p.ink_2,
            _ => p.ink,
        }
    };
    let picked = matches!(style, Style::Radio(true));
    let core = row()
        .key(key_for(control))
        .h(CONTROL_REGULAR)
        .min_w(0.)
        .shrink()
        .center()
        .gap(5.)
        .px(if matches!(style, Style::Pill) {
            S12
        } else {
            S10
        })
        .radius(if matches!(style, Style::Pill) {
            14.
        } else {
            RADIUS_CONTROL
        })
        .role(if matches!(style, Style::Radio(_)) {
            "radio"
        } else {
            "button"
        })
        .label(spoken)
        .focusable(off.is_none())
        .disabled(off.is_some())
        .keyboard_focus_only()
        .children((control == Control::Copy).then(|| icon(&icons::COPY, 14., ink).a11y_hidden()))
        .child(
            text(words)
                .font(face(12., MEDIUM))
                .min_w(0.)
                .shrink()
                .truncate()
                .color(ink)
                .a11y_hidden(),
        );
    let core = if matches!(style, Style::Link) {
        core.px(0.)
    } else {
        core.fill(if picked { p.picked_wash } else { p.sheet })
            .border(
                1.,
                if picked {
                    p.picked_rule
                } else {
                    p.control_rule
                },
            )
            .border_layout()
    };
    let core = if matches!(style, Style::Radio(_)) {
        core.checked(picked)
    } else {
        core
    };
    if off.is_some() {
        core
    } else {
        core.cursor(Cursor::Pointer).hover(p.sheet_3)
    }
}

fn bound(s: &App, control: Control, words: &str, style: Style) -> El {
    pressable(button(s, control, words, style, None), move |s, tx| {
        fields::act(s, control, tx)
    })
}
