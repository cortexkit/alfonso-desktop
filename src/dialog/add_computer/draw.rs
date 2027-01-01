use std::rc::Rc;

use alfonso_core::panes::computers::add_computer::{
    Attempt, Button, Field, Look, Press, RowKey, Title, clock_text, words,
};
use rune::{
    Align, El, GrowthSpec, Key, LiveRegion, Mods, ScrollSpec, Tx, col, el, row, text_input,
};
use sentences::{Language, Sentence};

use super::{FIELD, MAIN, Opened, SECOND, in_window_mut, press, submit};
use crate::dialog::{BODY_TAB, Foot, FootAction, Frame, Ground, Head};
use crate::palette::Palette;
use crate::state::{App, InWindow};
use crate::ui::{
    self, SEMIBOLD,
    action::{self, Size, Weight},
    scale::{
        BODY, CAPTION, COMPUTER_ADD_CODE, COMPUTER_ADD_CODE_FIELD, COMPUTER_NAME, COMPUTER_NOTE,
        CONTROL_REGULAR, HEADING, RADIUS_CONTROL, RADIUS_PANEL, S4, S8, S10, S12, S16,
    },
};

mod room;

const CODE_WIDTH: f32 = 480.;
pub(in crate::dialog) const QUESTION_WIDTH: f32 = 570.;
const ROW_HEIGHT: f32 = 33.;
const BUTTON_WIDTH: f32 = 206.;
const WARNING_TEXT: rune::TextStyle = rune::TextStyle {
    weight: SEMIBOLD,
    ..BODY
};

pub(super) fn page(s: &InWindow, opened: &Opened, attempt: &Attempt, width: f32) -> Frame {
    let p = &s.palette;
    let page = attempt.page();
    let zone = s.zone();
    let text = |line: &Sentence| clock_text(line, &zone);
    let clock = words::Clock {
        now: s.fleet_model().now,
        zone: &zone,
    };
    let words = words::page(Language::English, &page, &clock);
    let title = text(&words.title);
    let is_question = page.title != Title::AddAComputer;
    let warning = page.ground == alfonso_core::panes::computers::add_computer::Ground::Warning;
    let room = attempt
        .question_page()
        .map(|question| room::of(question, &clock, width));
    let ink = if warning { p.ask_ink } else { p.ink };
    let mut head = Head::new(s, &title).title_content(
        rune::text(&title)
            .font(HEADING)
            .color(ink)
            .key("computer-add-title")
            .role("heading")
            .label(&title)
            .min_w(0.)
            .w_full()
            .shrink()
            .truncate()
            .live_region(LiveRegion::Polite),
    );
    if warning {
        head.fill = Some(p.ask_wash);
    }
    let replacement = (!is_question).then(|| attempt.sentence()).flatten();
    let texts = if let Some(sentence) = replacement {
        if page.texts.first() == Some(&alfonso_core::panes::computers::add_computer::Text::NotAdded)
        {
            // A service-specific reason must not replace the known result.
            words
                .texts
                .iter()
                .take(1)
                .map(text)
                .chain([sentence.to_owned()])
                .collect()
        } else {
            vec![sentence.to_owned()]
        }
    } else {
        words.texts.iter().map(text).collect()
    };
    let mut card = col()
        .key("computer-add-card")
        .w_full()
        .min_w(0.)
        .gap(S4)
        .children(words.strong.as_ref().map(|strong| {
            rune::text(text(strong))
                .font(WARNING_TEXT)
                .color(ink)
                .wrap_anywhere()
        }))
        .children(texts.into_iter().map(|line| paragraph(p, line)));
    if let Some(room) = room.as_ref().filter(|_| is_question) {
        card = card.h(room.card);
    }
    if warning {
        card = card
            .padding(S10)
            .radius(RADIUS_PANEL)
            .fill(p.ask_wash)
            .border(1., p.ask_rule)
            .border_layout();
    }
    let mut body = col().w_full().min_w(0.).padding(S16).gap(S12).child(card);
    if page.field == Some(Field::Digits) {
        body = body.child(field(s, opened));
    }
    if let Some(heading) = words.heading.as_ref() {
        let heading = text(heading);
        let rows = Rc::new(words.rows);
        let keys = Rc::clone(&rows);
        let long = rows.len() > 4;
        let height = ROW_HEIGHT * rows.len().min(4) as f32 + 2.;
        let stack = col()
            .w_full()
            .min_w(0.)
            .growth(GrowthSpec::default())
            .virtual_rows(
                rows.len(),
                ROW_HEIGHT,
                move |_: &App, at| row_key(&keys[at].key).into(),
                move |s: &App, at| {
                    let zone = s.zone();
                    let text = |line: &Sentence| clock_text(line, &zone);
                    let line = &rows[at];
                    let p = &s.palette;
                    let name = text(&line.name);
                    let detail = line.says.as_ref().map(text);
                    let spoken = detail
                        .as_ref()
                        .map_or_else(|| name.clone(), |detail| format!("{name}, {detail}"));
                    row()
                        .role("listitem")
                        .label(spoken)
                        .w_full()
                        .min_w(0.)
                        .h(ROW_HEIGHT)
                        .gap(S8)
                        .px(S10)
                        .center_y()
                        .child(
                            rune::text(name)
                                .font(COMPUTER_NAME)
                                .color(p.ink)
                                .min_w(0.)
                                .shrink()
                                .truncate()
                                .a11y_hidden(),
                        )
                        .children(detail.map(|line| {
                            rune::text(line)
                                .font(COMPUTER_NOTE)
                                .color(p.ink_2)
                                .a11y_hidden()
                        }))
                },
            );
        let list = col()
            .key("computer-add-list")
            .role("list")
            .label(&heading)
            .w_full()
            .min_w(0.)
            .h(height)
            .fill(p.sheet_2)
            .radius(RADIUS_PANEL)
            .border(1., p.control_rule)
            .border_layout()
            .scroll(ScrollSpec::default())
            .focusable(long)
            .tab_index(BODY_TAB)
            .child(stack);
        body = body.child(
            col()
                .w_full()
                .gap(S4)
                .child(
                    rune::text(&heading)
                        .font(CAPTION)
                        .color(p.ink_2)
                        .role("heading"),
                )
                .child(list),
        );
    }
    if is_question {
        let below = words.below.iter().map(text).collect::<Vec<_>>();
        let lines = col()
            .w_full()
            .gap(S4)
            .children(below.iter().cloned().map(|line| paragraph(p, line)));
        let mut block = col().key("computer-add-below").w_full();
        if let Some(room) = &room {
            block = block.h(room.below);
            if room::height(&below, (width - 2. * S16).max(1.)) > room.below {
                block = block
                    .scroll(ScrollSpec::default())
                    .focusable(true)
                    .tab_index(BODY_TAB)
                    .label("About these computers");
            }
        }
        body = body.child(block.child(lines));
        let note = attempt
            .sentence()
            .map(str::to_owned)
            .or_else(|| words.note.as_ref().map(text));
        body = body.child(
            col()
                .key("computer-add-note-box")
                .h(BODY.line_height)
                .w_full()
                .children(note.map(|line| {
                    paragraph(p, line)
                        .key("computer-add-note")
                        .live_region(LiveRegion::Polite)
                })),
        );
    }
    let mut footer = Foot::new([]);
    if let Some(hint) = page
        .main
        .filter(|button| super::takes_return(*button, opened.code.ready()))
        .and(words.main.as_ref())
        .map(text)
    {
        footer.named_hint(&["Return"], hint);
        if page.main.is_some_and(|button| button.press == Press::Done) {
            footer.hide_escape_hint();
        }
    }
    footer.actions.extend([
        footer_button(
            s,
            opened,
            attempt,
            page.second,
            words.second.as_ref().map(text),
            SECOND,
            is_question,
        ),
        footer_button(
            s,
            opened,
            attempt,
            page.main,
            words.main.as_ref().map(text),
            MAIN,
            is_question,
        ),
    ]);
    Frame {
        width: if is_question {
            QUESTION_WIDTH
        } else {
            CODE_WIDTH
        },
        label: title,
        ground: Ground::Flat(p.sheet),
        focus_surface: page.field.is_none(),
        scroll: true,
        head,
        body,
        foot: footer,
    }
}

fn row_key(key: &RowKey) -> String {
    match key {
        RowKey::Computer(id) => format!("computer-add-computer-{id}"),
        RowKey::ThisDevice => "computer-add-this-computer".into(),
    }
}

fn paragraph(p: &Palette, line: String) -> El {
    rune::text(line)
        .font(BODY)
        .color(p.ink_2)
        .min_w(0.)
        .w_full()
        .wrap()
        .wrap_anywhere()
}

fn footer_button(
    s: &InWindow,
    opened: &Opened,
    attempt: &Attempt,
    button: Option<Button>,
    words: Option<String>,
    control: &'static str,
    fixed: bool,
) -> FootAction {
    // Keep the control key for keyboard focus. Change the row key with the
    // question so releasing a pointer can't press the replacement.
    let reviewed = |face, width| {
        FootAction::fixed(face, width).bind(|face| {
            row()
                .key(format!(
                    "{control}-question-{}-{}",
                    opened.id,
                    attempt.edition()
                ))
                .child(face)
        })
    };
    let Some((button, words)) = button.zip(words) else {
        let width = if fixed { BUTTON_WIDTH } else { 0. };
        return reviewed(
            el().key(control).w(width).h(CONTROL_REGULAR).a11y_hidden(),
            width,
        );
    };
    let id = opened.id;
    let key = attempt.key(button);
    let is_continue = button.press == Press::Continue;
    let working = button.works && !(attempt.confirming() && control == SECOND);
    let enabled = working && (!is_continue || opened.code.ready());
    let weight = match button.look {
        Look::Strong => Weight::Primary,
        Look::Plain => Weight::Plain,
        Look::Red => Weight::PlainDanger,
    };
    let face = if !working && fixed && control == MAIN {
        action::waiting_face(&s.palette, &words, &words, weight, Size::Form, BUTTON_WIDTH).0
    } else {
        action::button(&s.palette, &words, weight, Size::Form, enabled)
    };
    let width = if fixed {
        BUTTON_WIDTH
    } else {
        action::draw(&s.palette, &words, weight, Size::Form, None, BUTTON_WIDTH).1
    };
    let face = face.key(control).tab_index(BODY_TAB).w(width).shrink_by(0.);
    let face = if enabled {
        ui::pressable(face, move |s: &mut App, tx| {
            if is_continue {
                submit(s, id, tx);
            } else {
                press(s, id, key, control, tx);
            }
        })
    } else {
        face
    };
    reviewed(face, width)
}

fn field(s: &InWindow, opened: &Opened) -> El {
    let p = &s.palette;
    let window = s.id();
    let mut field = text_input(&opened.code.edit, COMPUTER_ADD_CODE)
        .key(FIELD)
        .label("Twelve-digit code")
        .single_line()
        .secure()
        .revealed(true)
        .max_len(14)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .h(COMPUTER_ADD_CODE_FIELD)
        .align_y(Align::Center)
        .w_full()
        .px(S12)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .tab_index(BODY_TAB)
        .autofocus();
    if opened.code.has_qr() {
        field = field.placeholder("Code from the QR picture", p.ink_2);
    }
    let id = opened.id;
    field
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| {
                in_window_mut(s, window)
                    .filter(|open| open.id == id)
                    .map(|open| &mut open.code.edit)
            })
        })
        .on_input_change(move |s: &mut App, _| {
            if let Some(opened) = in_window_mut(s, window).filter(|open| open.id == id) {
                opened.code.changed();
            }
        })
        .on_input_paste(
            move |s: &mut App, content: &rune::ClipboardContent, _: &mut Tx| {
                if let Some(opened) = in_window_mut(s, window).filter(|open| open.id == id) {
                    opened.code.paste(content.text());
                }
                true
            },
        )
        .on_input_key(move |s: &mut App, event, tx| {
            if event.key == Key::Enter && event.mods == Mods::default() {
                if !tx.key_repeat() {
                    submit(s, id, tx);
                }
                return true;
            }
            let Some(opened) = in_window_mut(s, window).filter(|open| open.id == id) else {
                return false;
            };
            if !matches!(
                event.key,
                Key::Command('v') | Key::Insert | Key::Modifier { .. }
            ) {
                opened.code.clear_qr();
            }
            match &event.key {
                Key::Backspace | Key::Delete if event.mods == Mods::default() => {
                    opened.code.delete_gap(event.key == Key::Backspace)
                }
                Key::Text(text) => !text.bytes().all(|byte| byte.is_ascii_digit()),
                _ => false,
            }
        })
}
