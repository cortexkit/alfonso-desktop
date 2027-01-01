//! The ask dialog's drawing pieces: sections and
//! their cards, option rows with their number chips, a form's questions,
//! fields and message boxes, a send kept for the person to send again,
//! thread bubbles, attachment rows, a closed ask's outcome, and the
//! footer's controls. What a press sends is `send.rs`'s.

use std::collections::HashMap;
use std::rc::Rc;

use alfonso_core::model::{Ask, AskOption, Attachment, Form, Question, QuestionKind};
use alfonso_core::panes::ask_dialog::answer::{self, Entered, Pick};
use alfonso_core::panes::ask_dialog::file_news::{self, Answered, LooseAnswer};
use alfonso_core::panes::ask_dialog::notes_with_answer::{
    RowWords, open_earlier_label, readied, with_notes,
};
use alfonso_core::panes::ask_dialog::{self as rules, OutcomeLine, OutcomeMark, ThreadLine};
use alfonso_core::wire::artifacts::Kind;
use alfonso_core::wire::notes::Waiting;
use rune::{Color, Cursor, El, ScrollSpec, TextEdit, TextStyle, col, el, row, text};
use rune_kit::TextArea;

use super::closed_draft::{self, Slot, ToChat};
use super::form_sight::{self, Part};
use super::send::check::{self, Drawn};
use super::{SERIF, photos, question_box, send};
use crate::chat::composer;
use crate::composer_mentions::{self as mentions, BoxAt};
use crate::dialog::{FootAction, Weight, foot_action_with_icon};
use crate::icons;
use crate::palette::Palette;
use crate::state::{App, InWindow};
use crate::ui::action;
use crate::ui::scale::{
    CONVERSATION_FADE, META, RADIUS_CARD, RADIUS_CHIP, RADIUS_CONTROL, S2, S4, S6, S8, S10, S12,
    S16,
};
use crate::ui::tables::{id_of, with_tables};
use crate::ui::tick::{round_mark_in, tick_box_in};
use crate::ui::{self, REGULAR, SEMIBOLD, icon, label};
use alfonso_core::panes::ask_dialog::composer::MentionField;

/// The height of a composer's buttons and of one line of its text, and the
/// room the composer's card keeps around them (`look::composer`).
const CONTROL: f32 = 30.;
const INSET: f32 = 5.;

/// How round a message box with one line of text is: half the height its
/// buttons and its inset give it, so it reads as a capsule.
pub(super) const BOX_RADIUS: f32 = (CONTROL + 2. * INSET + 2. * BOX_EDGE) / 2.;

/// The width of a message box's hairline edge.
pub(super) const BOX_EDGE: f32 = 1.;

/// The type of the words in a message box, and how far in from the box's
/// edge they start when no button stands before them: the box's own inset,
/// then the padding of the kit text area that holds them.
pub(super) fn box_words(kit: &rune_kit::Kit) -> (TextStyle, f32) {
    let area = kit
        .metrics
        .text_area
        .unwrap_or_else(|| rune_kit::TextAreaMetrics::kit(kit));
    (area.style, INSET + area.padding)
}

/// The room between a column's scrolling sections and the box kept at its
/// bottom ([`with_composer`]).
pub(super) const COMPOSER_GAP: f32 = 14.;

/// The face the dialog's message boxes share, `radius` round: the sheet's
/// soft white inside a hairline edge, with a light shadow under it. A
/// field drawn with it reads as one of the dialog's places to write.
pub(super) fn box_face(body: El, radius: f32, p: &Palette) -> El {
    body.radius(radius)
        .fill(p.sheet)
        .border(BOX_EDGE, p.rule)
        .border_layout()
        .shadow(1., 2., p.attachment_shadow)
}

/// The key of the field for an answer in the person's own words.
pub(super) const OWN_WORDS: &str = "ask-own-words";
/// The key of the field for a question to the agent.
pub(super) const QUESTION: &str = "ask-question-field";

/// The key of form question `index`'s field.
pub(super) fn form_field(index: usize) -> String {
    format!("ask-form-field-{index}")
}

/// The agent's words, `text`, as selectable Markdown at `size` points in
/// `colour`. A link in them opens where the same link opens in a chat, and
/// each line ends where its writer ended it.
pub(super) fn prose(s: &App, text: &str, size: f32, colour: Color) -> El {
    let style = prose_style(s, size, colour);
    let text = &*alfonso_core::own_lines::kept(text);
    with_tables(
        s,
        text,
        || id_of(text),
        style,
        |style| ui::reply_prose(s, text.to_string(), open_link).style(style),
    )
    .w_full()
}

const CARD_PADDING: f32 = 14.;
const EDGE: f32 = 1.;

pub(super) fn explanation(s: &App, text: &str, key: &str, width: f32) -> El {
    let style = prose_style(s, 13.5, s.palette.ink_2);
    let text = &*alfonso_core::own_lines::kept(text);
    with_tables(
        s,
        text,
        || format!("ask-{key}"),
        style,
        |style| {
            ui::with_diagrams(
                ui::reply_prose(s, text.to_string(), open_link),
                style,
                width - 2. * (CARD_PADDING + EDGE),
                format!("ask-diagram-{key}"),
            )
        },
    )
    .w_full()
}

/// A link in the ask's own words was pressed. Rune draws a link as one
/// whether or not anything answers its press, so every text of the ask
/// that can hold a link passes this: an agent names its evidence by link
/// (a file on this computer, an artifact, another ask), and a link that
/// does nothing reads as a broken app. The reader opens over the ask and
/// closing it returns to the ask with its answer fields as they were.
fn open_link(s: &mut App, href: &str, tx: &mut rune::Tx) {
    super::thread::remember(s, tx);
    super::open_link(s, href, tx);
}

fn prose_style(s: &App, size: f32, colour: Color) -> rune_kit::MarkdownStyle {
    crate::ui::markdown_fonts(
        crate::ui::markdown_style(s),
        TextStyle::new(size, REGULAR).lh(size * 1.45),
    )
    .text(colour)
}

/// The width of the strip at the left of a quote in the thread.
const QUOTE_STRIP: f32 = 3.;

/// A thread entry's words. A quote in them has a strip in the accent colour
/// of the agent that asked ([`super::question_box::strip`]) and its words in
/// the secondary text colour. Its text starts 0.9 of the text size after the strip.
fn thread_words(s: &InWindow, words: &str, at: usize, room: f32) -> El {
    const SIZE: f32 = 13.5;
    let style = prose_style(s, SIZE, s.palette.ink).quote(
        super::question_box::strip(s, s.id()),
        QUOTE_STRIP,
        SIZE * 0.9,
        s.palette.ink_2,
    );
    let words = alfonso_core::own_lines::kept(words);
    // The bubble is as wide as its words, so it has to be measured anew once there
    // is room for more.
    let id = || format!("ask-reply-{at}-{room}");
    with_tables(s, &words, id, style, |style| {
        let sent = mentions::sent(s, s.id(), &words);
        let sent = ui::links::linked(s, sent, &words, None, open_link);
        ui::with_diagrams(sent, style, room, format!("ask-reply-diagram-{at}"))
            .wrap_anywhere(true)
            .selectable(true)
    })
    .w_full()
}

/// A section of the ask: its caption in small capitals on the dialog's
/// ground, then what it holds.
pub(super) fn section(title: &str, body: El, p: &Palette) -> El {
    section_under(label(title.to_uppercase(), 11., SEMIBOLD, p.ink_3), body)
}

pub(super) fn section_under(caption: El, body: El) -> El {
    col()
        .w_full()
        .gap(S8)
        .child(caption.w_full().min_w(0.).truncate().px(S4))
        .child(body)
}

/// What a section holds, as a card on the dialog's ground.
pub(super) fn card(body: El, p: &Palette) -> El {
    col()
        .w_full()
        .px(CARD_PADDING)
        .py(S12)
        .radius(12.)
        .fill(p.sheet)
        .border(EDGE, p.rule)
        .border_layout()
        .child(body)
}

/// A column of sections that fades where more is out of sight. `top_inset`
/// puts the space above the first section inside the clip: at the top the
/// section starts in the same place, but when scrolled that space can show
/// the bottom of an earlier section.
pub(super) fn scrolling(key: &str, sections: Vec<El>, height: Option<f32>, top_inset: f32) -> El {
    // Paging starts the next page at the lines covered by the button at the
    // foot of the card. It does not reveal a picked row.
    let column = ui::scroll_fade_only(
        col()
            .key(key.to_string())
            .w_full()
            .min_h(0.)
            .mt(-top_inset)
            .gap(20.)
            .scroll(ScrollSpec::default()),
        CONVERSATION_FADE,
    )
    .children(sections.into_iter().enumerate().map(|(i, section)| {
        if i == 0 && top_inset > 0. {
            section.mt(top_inset)
        } else {
            section
        }
    }));
    match height {
        Some(height) => column.max_h(height + top_inset),
        None => column.grow(1.).shrink(),
    }
}

/// What stands under the scrolling sections: the message box, and above it
/// the card with a closed form's kept answers.
#[derive(Default)]
pub(super) struct Below {
    pub(super) card: Option<El>,
    pub(super) composer: Option<El>,
}

impl From<El> for Below {
    fn from(composer: El) -> Self {
        Self {
            card: None,
            composer: Some(composer),
        }
    }
}

/// `scrolling` over `below`, `height` tall: the sections scroll in what
/// it leaves, and the message box stays at the bottom, as a chat's does.
pub(super) fn with_composer(
    scrolling: El,
    below: Below,
    strip: Option<El>,
    newest: Option<El>,
    height: f32,
) -> El {
    col()
        .key(super::CONVERSATION_AND_COMPOSER)
        .w_full()
        .h(height)
        .gap(COMPOSER_GAP)
        .children(strip)
        .children(newest)
        .child(scrolling)
        .children(below.card)
        .children(below.composer)
}

pub(super) const QUESTION_SECTION: &str = "ask-clarification-composer";
const REPLY_ROOM: f32 = 2. * super::strip::HEIGHT + super::newest::RESERVED + 1.;

fn editor_limit(height: f32) -> f32 {
    let separator = 2. * S8 + 1.;
    let question_heading = 78.;
    (height - separator - question_heading - REPLY_ROOM - COMPOSER_GAP).max(CONTROL)
}

/// A short answer gives its spare space to the thread. When the draft
/// grows, keep at least the question heading and a reply in sight, with
/// room between the pinned files and the button that jumps to the newest reply.
pub(super) fn stacked(
    answers: El,
    thread: El,
    below: Below,
    files: Option<El>,
    newest: Option<El>,
    height: f32,
    p: &Palette,
) -> El {
    let chat = col()
        .key(super::CONVERSATION_AND_COMPOSER)
        .w_full()
        .h(0.)
        .grow(1.)
        .min_h(REPLY_ROOM)
        .children(files)
        .children(newest)
        .child(thread);
    col()
        .w_full()
        .h(height)
        .gap(COMPOSER_GAP)
        .child(
            col()
                .w_full()
                .h(0.)
                .grow(1.)
                .min_h(0.)
                .gap(S8)
                .child(answers.shrink())
                .child(el().w_full().h(1.).fill(p.ground_rule))
                .child(chat),
        )
        .children(below.card)
        .children(below.composer.map(|box_| {
            // Keyed, so a card that comes up above it as the question closes
            // doesn't take the keyboard from the box.
            col()
                .key("ask-composer-slot")
                .w_full()
                .max_h(editor_limit(height))
                .scroll(ScrollSpec::stick_bottom())
                .child(box_)
        }))
}

/// The question, in a card of the accent that marks what waits on the
/// person, with when it was asked. A closed ask no longer waits on the
/// person, so its card doesn't take that accent.
pub(super) fn question(s: &App, ask: &Ask, closed: bool, with_fonso: bool) -> El {
    let p = &s.palette;
    // An ask that another Fonso has looks like one that needs nothing of the person,
    // but it hasn't ended. Before its own read has landed, nobody knows when it was
    // asked.
    let says_when = !closed || (with_fonso && ask.at > 0);
    let when = rules::asked_when(ask, !says_when, s.model.now);
    let words = question_box::question_words(s, "ask-prompt", &ask.q)
        .font(TextStyle::new(18., SEMIBOLD).lh(26.).family(SERIF))
        .color(p.ink)
        .wrap_anywhere();
    col()
        .key("ask-question")
        .w_full()
        .gap(S6)
        .px(S16)
        .py(14.)
        .radius(14.)
        .fill(if closed { p.sheet } else { p.ask_wash })
        .border(1., if closed { p.rule } else { p.ask_rule })
        .border_layout()
        .children(ask.label.as_ref().map(|short| {
            question_box::question_words(s, "ask-label", short)
                .font(TextStyle::new(12.5, SEMIBOLD).lh(12.5 * crate::panes::LINE_HEIGHT))
                .color(p.ask_ink)
                .wrap_anywhere()
        }))
        .child(words)
        .children((!when.is_empty()).then(|| {
            // A question parked for later says so, with the person's note,
            // across from when it was asked.
            let kept = ask.kept.as_ref().filter(|_| !closed).map(rules::kept_line);
            let spaced = kept.is_some();
            row()
                .w_full()
                .gap(S6)
                .center_y()
                .justify_end()
                .children(spaced.then(|| icon(&icons::BOOKMARK, 12., p.ask_ink).a11y_hidden()))
                .children(kept.map(|line| {
                    label(line.clone(), 12., SEMIBOLD, p.ask_ink)
                        .key("ask-kept")
                        .min_w(0.)
                        .shrink()
                        .truncate()
                        .help(line)
                }))
                .children(spaced.then(|| el().grow(1.)))
                .child(label(
                    when,
                    12.,
                    REGULAR,
                    if closed { p.ink_3 } else { p.ask_ink },
                ))
        }))
}

/// The height of the tag a readied option carries on its lower edge.
const READIED_TAG: f32 = 16.;

pub(super) fn readied_edge(index: usize, words: &str, danger: bool, p: &Palette) -> El {
    row()
        .key(format!("option-{}-tag", index + 1))
        .pin(None, None, Some(12.), Some(-READIED_TAG / 2.))
        .h(READIED_TAG)
        .px(S8)
        .center()
        .radius(READIED_TAG / 2.)
        .fill(if danger {
            p.danger
        } else {
            p.picked_rule_strong
        })
        .child(label(words.to_owned(), 11., SEMIBOLD, p.sheet))
}

/// On the narrow side of a dragged divider, reserving another column for
/// Recommended would leave just a few letters per line for the answer.
const NOTE_BELOW: f32 = 380.;

/// One option as a card: its number key, its label and what it covers,
/// and "Recommended" when the agent recommends it. A first press readies it
/// (`armed`), which the card shows by its colour and a tag asking for the
/// second press; a second press answers with it. The tag sits on the card's
/// lower edge, outside the row's layout, so readying an option moves and
/// re-wraps nothing. It names the notes that go with the answer (`notes`) and
/// says that the words in the box for the person's own answer (`text`) don't.
/// The card stands in an element keyed by the option and the question as
/// drawn ([`Drawn::parent`]).
pub(super) fn option_row(
    s: &InWindow,
    index: usize,
    option: &AskOption,
    armed: bool,
    text: bool,
    notes: Waiting,
    width: f32,
) -> El {
    let p = &s.palette;
    let chip = row()
        .size(20., 20.)
        .radius(5.)
        .fill(p.sheet_3)
        .center()
        .child(label(rules::option_number(index), 11., SEMIBOLD, p.ink_3));
    let words = col()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .gap(3.)
        .child(
            question_box::face(format!("ask-option-{index}-label"), &option.label)
                .font(TextStyle::new(14., SEMIBOLD).lh(14. * crate::panes::LINE_HEIGHT))
                .color(if option.danger { p.danger } else { p.ink })
                .wrap_anywhere(),
        )
        .children(option.detail.as_deref().map(|detail| {
            question_box::face(format!("ask-option-{index}-detail"), detail)
                .font(TextStyle::new(12., REGULAR).lh(12. * crate::panes::LINE_HEIGHT))
                .color(if option.danger { p.danger } else { p.ink_3 })
                .wrap_anywhere()
        }));
    let mut note =
        rules::option_note(option).map(|note| label(note, 12., SEMIBOLD, p.ink_3).wrap_anywhere());
    let words = words.children(note.take_if(|_| width < NOTE_BELOW));
    // Half on the card and half in the gap under it: the card's bottom
    // padding and the gap between cards are both wider than the half tag.
    let tag = armed.then(|| {
        let words = readied(rules::readied_tag(option), text, notes);
        readied_edge(index, &words, option.danger, p)
    });
    // What the card answers with as shown: the option, the question as filed, and
    // the photos and kept answer that go with an answer.
    let drawn = Drawn::of(s, s.id(), check::Kind::Answer, &[], Some(index));
    let parent = Drawn::parent(drawn.as_ref(), &send::option_key(index));
    let card = row()
        .key(send::option_key(index))
        .role("button")
        .label(alfonso_core::panes::notices_panel::preview_words(
            &option.label,
        ))
        .w_full()
        .items_baseline()
        .gap(S12)
        .px(S12)
        .py(S10)
        .radius(10.)
        .fill(if armed {
            if option.danger {
                p.neutral_wash
            } else {
                p.picked_wash
            }
        } else {
            p.sheet
        })
        .border(
            1.,
            if armed {
                if option.danger {
                    p.danger
                } else {
                    p.picked_rule
                }
            } else if option.danger {
                p.danger.alpha(0.5)
            } else {
                p.rule
            },
        )
        .border_layout()
        .hover_border(if armed {
            if option.danger {
                p.danger
            } else {
                p.picked_rule
            }
        } else {
            p.rule_2
        })
        .cursor(Cursor::Pointer)
        .child(chip.self_start())
        .child(words)
        .children(note)
        .children(tag)
        .on_press(move |s: &mut App, tx: &mut rune::Tx| {
            let here = tx.window_key();
            if Drawn::still(
                drawn.as_ref(),
                s,
                here,
                (check::Kind::Answer, &[], Some(index)),
            ) {
                send::option_clicked(s, index, tx);
            }
        });
    col().key(parent).w_full().child(card)
}

/// The type sizes of an answer that can only be read, and of what stands with it. They
/// are those of the same words where the person can press them.
const READ_ANSWER: f32 = 14.;
const READ_NOTE: f32 = 12.;
const READ_TITLE: f32 = 13.5;
const READ_SUBTITLE: f32 = 12.5;
/// The space between an answer and its note.
const READ_NOTE_GAP: f32 = 3.;

/// What stands under a question that another Fonso has, in the place of the ways to
/// answer: whom `asker` asked, and the answers there are to choose from, as words
/// alone. None before the question's own read has said who has it.
pub(super) fn to_read(s: &InWindow, ask: &Ask, asker: &str, width: f32) -> Option<El> {
    let p = &s.palette;
    let line = ask
        .recipient
        .as_ref()?
        .not_yours(asker, sentences::Language::English);
    let mut rows: Vec<Vec<El>> = Vec::new();
    let one = |key: String, words: &str, detail: Option<&str>, recommended: bool| {
        let mut note =
            recommended.then(|| label(rules::RECOMMENDED, READ_NOTE, SEMIBOLD, p.ink_3).nowrap());
        let words = col()
            .grow(1.)
            .shrink()
            .min_w(0.)
            .gap(READ_NOTE_GAP)
            .child(
                question_box::question_words(s, format!("{key}-label"), words)
                    .font(
                        TextStyle::new(READ_ANSWER, SEMIBOLD)
                            .lh(READ_ANSWER * crate::panes::LINE_HEIGHT),
                    )
                    .color(p.ink)
                    .wrap_anywhere(),
            )
            .children(detail.map(|detail| {
                question_box::words(s, format!("{key}-detail"), detail)
                    .font(
                        TextStyle::new(READ_NOTE, REGULAR)
                            .lh(READ_NOTE * crate::panes::LINE_HEIGHT),
                    )
                    .color(p.ink_3)
                    .wrap_anywhere()
            }))
            .children(note.take_if(|_| width < NOTE_BELOW));
        row()
            .key(key)
            .w_full()
            .items_baseline()
            .gap(S12)
            .px(S4)
            .py(S10)
            .child(words)
            .children(note)
    };
    match &ask.form {
        None => rows.extend((!ask.options.is_empty()).then(|| {
            let options = ask.options.iter().enumerate();
            options
                .map(|(at, option)| {
                    let detail = option.detail.as_deref();
                    one(format!("ask-read-{at}"), &option.label, detail, option.rec)
                })
                .collect()
        })),
        Some(form) => rows.extend(form.questions.iter().enumerate().map(|(at, question)| {
            let key = format!("ask-read-{at}");
            let recommended = rules::recommended_ids(question);
            let title = question_box::question_words(s, format!("{key}-title"), &question.title)
                .font(TextStyle::new(READ_TITLE, SEMIBOLD))
                .color(p.ink_2)
                .px(S4)
                .wrap_anywhere();
            let subtitle = question.subtitle.as_deref().map(|subtitle| {
                question_box::words(s, format!("{key}-subtitle"), subtitle)
                    .font(TextStyle::new(READ_SUBTITLE, REGULAR))
                    .color(p.ink_3)
                    .px(S4)
                    .wrap_anywhere()
            });
            let choices: Vec<El> = match &question.kind {
                QuestionKind::Single(choices) | QuestionKind::Multi(choices) => {
                    let choices = choices.iter().enumerate();
                    choices
                        .map(|(choice, held)| {
                            let detail = held.detail.as_deref();
                            let recommended = recommended.contains(&held.id);
                            one(format!("{key}-{choice}"), &held.label, detail, recommended)
                        })
                        .collect()
                }
                _ => {
                    let text = rules::recommended_text(question);
                    let said = !text.trim().is_empty();
                    said.then(|| one(format!("{key}-text"), &text, None, true))
                        .into_iter()
                        .collect()
                }
            };
            std::iter::once(title)
                .chain(subtitle)
                .chain(choices)
                .collect()
        })),
    }
    let groups = rows.into_iter().map(|rows| {
        let mut list = col().w_full();
        for (at, row) in rows.into_iter().enumerate() {
            if at > 0 && ask.form.is_none() {
                list = list.child(el().w_full().h(1.).fill(p.rule_2));
            }
            list = list.child(row);
        }
        list
    });
    let line = text(line)
        .font(crate::ui::scale::QUESTION)
        .color(p.ink_2)
        .key("ask-not-yours")
        .px(S4)
        .wrap();
    Some(
        col()
            .key("ask-to-read")
            .w_full()
            .gap(S8)
            .child(line)
            .children(groups),
    )
}

/// What Return does in a text field of the dialog.
#[derive(Clone, Copy)]
pub(super) enum Submit {
    /// Sends the person's own words.
    Answer,
    /// Sends the question to the agent.
    Question,
    /// Gives the keyboard back to the dialog, at form question `index`, as
    /// a one-line form field does.
    Back(usize),
    /// Starts a new line, in a long answer.
    Lines,
}

pub(super) fn field_changed(
    s: &mut App,
    window: impl crate::state::Which,
    ask: &str,
    field: &str,
    form_index: Option<usize>,
) {
    super::keep_reading_position(s, window, ask);
    super::keep_field(s, window, ask, field);
    if let Some(index) = form_index {
        send::typed(s, window, index);
    }
}

/// Bind the answer and clarification boxes, including the fields above their
/// quotes. A closed question keeps the same keys but sends to the Fonso's chat.
pub(super) fn message_field(
    area: TextArea,
    ask: String,
    slot: Slot,
    before: Option<usize>,
    to_chat: Option<Rc<ToChat>>,
) -> TextArea {
    let act = move |s: &mut App, does, tx: &mut rune::Tx| {
        if let Some(drawn) = &to_chat {
            closed_draft::act_on_key(s, drawn, does, before, tx);
        } else if matches!(does, alfonso_core::input::Does::Send { .. }) {
            match slot {
                Slot::Question => send::question(s, QUESTION, tx),
                Slot::Answer | Slot::Form => send::own_words(s, OWN_WORDS, tx),
            }
        } else {
            let which = tx.window_key();
            let field = slot.field();
            let draft = super::field_editor(s, which, &ask, field);
            match before {
                Some(index) => draft.field(index),
                None => &mut draft.after,
            }
            .insert("\n");
            field_changed(s, which, &ask, field, None);
        }
    };
    let plain = act.clone();
    area.on_submit(move |s, tx| composer::message_submit(s, tx, &plain))
        .on_key(move |s, ev, tx| {
            // A form's shortcut still sends its answers from the clarification box.
            super::field_key(s, ev, tx) || composer::message_chord(s, ev, tx, &act)
        })
}

/// The text in field `name` of ask `ask`, as an editable box of `rows`
/// lines (at least, at most) that `spoken` names to a screen reader and
/// shows while empty, built as a chat's message box is. `typed` is the form
/// question whose answer its words are, and `to_chat` what the field's box
/// sends to the Fonso's chat once the ask closed.
#[allow(clippy::too_many_arguments)]
fn words(
    s: &InWindow,
    ask: &str,
    name: &str,
    spoken: &str,
    rows: (usize, usize),
    submit: Submit,
    typed: Option<usize>,
    to_chat: Option<&Rc<ToChat>>,
) -> El {
    // The window's own editors, or before its poll has made them, the
    // field's shared words as editors made from them would show them.
    let window = s.id();
    let key = (ask.to_string(), name.to_string());
    let made;
    let edit = match s.window().boxes.ask(&key) {
        Some(editor) => {
            editor.drew();
            &editor.draft.after
        }
        None => {
            made = s
                .panes
                .ask_dialog
                .drafts
                .get(&key)
                .map(|shared| {
                    crate::state::window::boxes::Editor::new(
                        shared,
                        crate::shown::ShownBy::peek(&s.model),
                    )
                    .draft
                    .after
                })
                .unwrap_or_else(|| TextEdit::new(""));
            &made
        }
    };
    let (held, field) = (ask.to_string(), name.to_string());
    let (changed_ask, changed_field) = (held.clone(), field.clone());
    let editor = edit;
    let area = TextArea::new(editor)
        .plain()
        .auto_grow(rows.0, rows.1)
        .width(None)
        .label(spoken)
        .placeholder(spoken)
        .on_edit(move |s: &mut App| &mut super::field_editor(s, window, &held, &field).after)
        .on_change(move |s: &mut App, tx| {
            field_changed(s, tx.window_key(), &changed_ask, &changed_field, typed)
        });
    let area = if let Some(field) = MentionField::from_draft_key(name) {
        let at = BoxAt::Ask {
            ask: ask.into(),
            field,
        };
        mentions::chips(s, editor, mentions::watch(area, at))
    } else {
        area
    };
    let paste_field = typed.map_or_else(
        || {
            photos::Destination::Composer(
                MentionField::from_draft_key(name).expect("ask composer field"),
            )
        },
        photos::Destination::FormField,
    );
    let paste_ask = ask.to_string();
    let area = area.on_input_paste(move |s: &mut App, content, tx| {
        photos::paste(s, &paste_ask, paste_field, content, tx)
    });
    let area = match submit {
        Submit::Answer | Submit::Question => message_field(
            area,
            ask.into(),
            Slot::of_field(name),
            None,
            to_chat.cloned(),
        ),
        Submit::Back(index) => area
            .on_key(super::field_key)
            .on_submit(move |s: &mut App, tx| {
                if let Some(super::Dialog::Ask(opened)) =
                    &mut *s.windows.get_mut(tx.window_key()).dialog
                {
                    opened.reached.question = index;
                }
                crate::ui::focus(tx, super::SURFACE);
            }),
        Submit::Lines => area.on_key(super::field_key),
    };
    area.build(&s.kit)
}

/// A form question's field: its words in a box with the field's border,
/// `key` naming it. Escape in it gives the keyboard back to the dialog.
#[allow(clippy::too_many_arguments)]
fn field(
    s: &InWindow,
    ask: &str,
    key: &str,
    name: &str,
    spoken: &str,
    rows: (usize, usize),
    submit: Submit,
    index: usize,
) -> El {
    let p = &s.palette;
    // Account for the kit text area's 8-point inset when padding the box.
    let body = el()
        .key(key.to_string())
        .w_full()
        .px(S4)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.rule_2)
        .border_layout()
        .cursor(Cursor::Text)
        .child(words(s, ask, name, spoken, rows, submit, Some(index), None));
    photos::drop_target(body, ask, photos::Destination::FormField(index))
}

/// Which of the dialog's two message boxes a composer is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Which {
    /// The answer in the person's own words.
    Answer,
    /// The question to the agent.
    Question,
}

impl Which {
    /// The field its words and its kept send are found by.
    fn field(self) -> &'static str {
        match self {
            Which::Answer => super::ANSWER,
            Which::Question => super::ASKED,
        }
    }

    /// The key of its field.
    fn key(self) -> &'static str {
        match self {
            Which::Answer => OWN_WORDS,
            Which::Question => QUESTION,
        }
    }

    /// The send its button presses.
    fn kind(self) -> check::Kind {
        match self {
            Which::Answer => check::Kind::Answer,
            Which::Question => check::Kind::Question,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum ComposerWait {
    Ready,
    Other(&'static str),
    Here(action::Waiting),
}

impl ComposerWait {
    pub(super) fn other(label: Option<&'static str>) -> Self {
        label.map_or(Self::Ready, Self::Other)
    }

    fn words(self, rest: &str) -> &str {
        match self {
            Self::Ready => rest,
            Self::Other(label) => label,
            Self::Here(wait) => wait.words(rest, "Sending…"),
        }
    }

    fn here(self) -> bool {
        matches!(self, Self::Here(_))
    }
}

/// A pending answer keeps its icon; its name and help can change without
/// making a short icon control wider. The press remains bound to the draft
/// shown when the button was drawn.
#[allow(clippy::too_many_arguments)]
fn send_button(
    which: Which,
    send: (&str, &str),
    ready: bool,
    off: bool,
    busy: ComposerWait,
    (drawn, fields): (Option<Drawn>, Vec<String>),
    to_chat: Option<Rc<ToChat>>,
    p: &Palette,
) -> El {
    let key = format!("{}-send", which.key());
    let parent = row().key(match &to_chat {
        Some(chat) => chat.parent(&key),
        None => Drawn::parent(drawn.as_ref(), &key),
    });
    let active_ink = (ready || busy.here()) && !matches!(busy, ComposerWait::Other(_));
    let title = busy.words(send.0);
    let button = row()
        .key(key.clone())
        .role("button")
        .preserve_focus_on_press(matches!(which, Which::Answer))
        .label(title.to_owned())
        .help(if busy.here() && title != send.0 {
            title
        } else {
            send.1
        })
        .size(CONTROL, CONTROL)
        .center()
        .radius(CONTROL / 2.)
        .fill(if active_ink { p.main_fill } else { p.sheet_3 })
        .child(icon(
            &icons::ARROW_UP,
            16.,
            if active_ink { p.sheet } else { p.ink_4 },
        ));
    if busy.here() {
        return parent.child(action::dim_waiting(
            button.focusable(true).keyboard_focus_only(),
        ));
    }
    if matches!(busy, ComposerWait::Other(_)) {
        return parent.child(button);
    }
    if off {
        return parent.child(button.disabled(true));
    }
    parent.child(
        button
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                if let Some(chat) = &to_chat {
                    closed_draft::pressed(s, chat, &key, tx);
                    return;
                }
                if !Drawn::still(
                    drawn.as_ref(),
                    s,
                    tx.window_key(),
                    (which.kind(), &fields, None),
                ) {
                    return;
                }
                match which {
                    Which::Answer => send::own_words(s, &key, tx),
                    Which::Question => send::question(s, &key, tx),
                }
            }),
    )
}

/// The link that edits a kept send instead of sending it again.
fn edit_instead(field: &'static str, p: &Palette) -> El {
    label(answer::EDIT_INSTEAD, 12., REGULAR, p.ink_2)
        .key(format!("{field}-edit"))
        .role("button")
        .label(answer::EDIT_INSTEAD_LABEL)
        .focusable(true)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut rune::Tx| send::edit_instead(s, field, tx))
}

/// A message box: its field in a capsule, with the button that
/// attaches photos before it when the ask takes them, and the send button
/// after it. `placeholder` is what the field shows while empty, `send` the
/// send button's label and tip, and `busy` what it is called while what it
/// sent is on its way. An answer kept with no answer back shows in its place,
/// as it was sent, and a press on it sends it again. Once the ask closed,
/// `after` is the opening that keeps the box, which then writes to the
/// Fonso's chat.
#[allow(clippy::too_many_arguments)]
pub(super) fn composer(
    s: &InWindow,
    (ask, agent): (&str, &str),
    which: Which,
    placeholder: &str,
    takes_photos: bool,
    stacked_height: Option<f32>,
    send: (&str, &str),
    busy: ComposerWait,
    after: Option<&super::Opened>,
    p: &Palette,
) -> El {
    let slot = match which {
        Which::Answer => Slot::Answer,
        Which::Question => Slot::Question,
    };
    let to_chat = after.and_then(|opened| ToChat::from(s, opened, slot).map(Rc::new));
    let chat_button = after.map(|opened| closed_draft::button(s, opened, slot));
    let to_the_fonso =
        after.map(|opened| rules::closed_draft::placeholder(&closed_draft::name(s, opened)));
    let placeholder = to_the_fonso.as_deref().unwrap_or(placeholder);
    let field = which.field();
    let key = which.key();
    let state = &s.panes.ask_dialog;
    let tray = takes_photos
        .then(|| super::photos::tray(s, ask, field))
        .flatten();
    let draft = state.composer(ask, field);
    let own = s.window().boxes.ask(&(ask.to_string(), field.to_string()));
    let quotes = if which == Which::Question {
        own.and_then(|own| super::question_box::tray(s, ask, &own.draft, to_chat.as_ref()))
    } else {
        None
    };
    // A question that wasn't taken stands in the thread instead, and holds
    // back only this box's Send.
    let kept = match which {
        Which::Answer => answer::kept_answer(state.kept_send(ask, field)),
        Which::Question => None,
    };
    let off = which == Which::Question && state.sent_questions.contains_key(ask);
    // The words go from the field, or from the send kept in its place.
    let fields = if kept.is_some() {
        Vec::new()
    } else {
        vec![field.to_owned()]
    };
    let drawn = Drawn::of(s, s.id(), which.kind(), &fields, None);
    if let Some(kept) = kept {
        let retry =
            move |s: &mut App, tx: &mut rune::Tx| send::own_words(s, &format!("retry-{field}"), tx);
        let (pressed, unchanged) = (drawn.clone(), fields.clone());
        let label = answer::retry_label(field);
        let block = col()
            .key(format!("retry-{field}"))
            .role("button")
            .preserve_focus_on_press(true)
            .label(busy.words(&label).to_owned())
            .focusable(true)
            .keyboard_focus_only()
            .w_full()
            .gap(S6)
            .px(14.)
            .py(S12)
            .radius(12.)
            .fill(p.sheet)
            .border(1., p.rule)
            .border_layout()
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                let here = tx.window_key();
                if Drawn::still(pressed.as_ref(), s, here, (which.kind(), &unchanged, None)) {
                    retry(s, tx);
                }
            })
            .on_key(move |s, ev, tx| {
                if ev.key != rune::Key::Enter
                    || ev.mods != rune::Mods::default()
                    || tx.focused() != Some(format!("retry-{field}").as_str())
                {
                    return false;
                }
                if !tx.key_repeat() {
                    retry(s, tx);
                }
                true
            })
            .children(tray)
            .children(quotes)
            .child(prose(s, kept, 13.5, p.ink).key(format!("frozen-{field}")))
            .child(
                row()
                    .w_full()
                    .gap(S6)
                    .center_y()
                    .child(retry_line(busy, p))
                    .child(send_button(
                        which,
                        send,
                        true,
                        false,
                        busy,
                        (drawn.clone(), fields),
                        None,
                        p,
                    )),
            )
            .child(row().child(if busy.here() {
                action::dim_waiting(edit_instead(field, p))
            } else {
                edit_instead(field, p)
            }));
        let block = if busy.here() {
            action::dim_waiting(block)
        } else {
            block
        };
        // Around the block, a key that changes with what it sends: see
        // [`Drawn::parent`].
        let parent = Drawn::parent(drawn.as_ref(), &format!("retry-{field}"));
        return col().key(parent).w_full().child(block);
    }
    let field_kind = MentionField::from_draft_key(field).expect("ask composer field");
    let target = photos::Destination::Composer(field_kind);
    let attach = photos::attach(s, ask, target, format!("{key}-photos"), CONTROL);
    let (submit, rows) = match which {
        Which::Answer => (Submit::Answer, (1, 5)),
        Which::Question => {
            // Use the sheet's height, not the shrinking conversation above the box:
            // the ask's own sheet, also when a dialog opened over it stands first.
            let level = crate::dialog::level_of(
                s,
                s.id(),
                |dialog| matches!(dialog, super::Dialog::Ask(opened) if opened.id == ask),
            );
            let height = rune::memo::layout_in_with(&level, super::SURFACE, |rect| rect[3]);
            let height = if tray.is_some() {
                // Photos share the editor's half of the dialog. Measure the room
                // outside the text viewport so the tray can wrap without hiding
                // the caption, and so the box's padding is counted only once.
                let box_key = super::composer_key(MentionField::Question);
                let box_height = rune::memo::layout_with(&box_key, |rect| rect[3]);
                let text_height =
                    rune::memo::layout_with(&format!("{QUESTION}/scroll"), |rect| rect[3]);
                height
                    .zip(box_height.zip(text_height))
                    .map(|(height, (body, text))| height - 2. * (body - text))
            } else {
                height
            };
            let mut lines = alfonso_core::panes::message_box::grows_to(height);
            if let Some(total) = stacked_height {
                // Include the caption, photos, quotes and note in the space
                // reserved for the editor. Only the text should scroll while typing.
                let section = rune::memo::layout_in_with(&level, QUESTION_SECTION, |rect| rect[3]);
                let input =
                    rune::memo::layout_in_with(&level, &format!("{QUESTION}/scroll"), |rect| {
                        rect[3]
                    });
                if let Some((section, input)) = section.zip(input) {
                    let room = editor_limit(total) - (section - input);
                    let line = box_words(&s.kit).0.line_height;
                    lines = lines.min(((room / line).floor() as usize).max(1));
                }
            }
            (Submit::Question, (1, lines))
        }
    };
    let at = BoxAt::Ask {
        ask: ask.into(),
        field: field_kind,
    };
    let ready = !super::relink::between(s, s.id())
        && match which {
            // A picture alone can be the whole question. An answer is
            // recorded as words, so it needs some.
            Which::Question => super::closed_draft::question_holds(s, ask),
            _ => {
                draft.is_some_and(|draft| !draft.text.trim().is_empty() || !draft.quotes.is_empty())
            }
        };
    let words = mentions::field(
        row()
            .w_full()
            .min_w(0.)
            .min_h(CONTROL)
            .center_y()
            .cursor(Cursor::Text),
        at.clone(),
    )
    .child(
        words(
            s,
            ask,
            field,
            placeholder,
            rows,
            submit,
            None,
            to_chat.as_ref(),
        )
        .grow(1.)
        .min_w(0.),
    );
    // A voice message records in place of the box's words, and its
    // microphone stands beside Send.
    let spot = crate::voice::Spot {
        at: crate::voice::VoiceBox::Ask {
            ask: ask.to_owned(),
            answer: which == Which::Answer,
        },
        alfonso: Some(agent.to_owned()),
        prefix: key.to_owned(),
        field: key.to_owned(),
    };
    let words = match crate::voice::strip(s, &spot) {
        Some(strip) => strip,
        None => words,
    };
    let shape = if tray.is_some() || quotes.is_some() {
        12.
    } else {
        BOX_RADIUS
    };
    // The photos and the quotes stand over the words, in the words' own
    // column: between the attach button and the send button. So a quote's
    // strip, and the words written before a quote, start where the words in
    // the field start, with or without an attach button beside them. The
    // quotes sit directly on the field, 3 pt under the box's inset; photos
    // keep 6 pt under them.
    let column = col()
        .key(format!("{key}-column"))
        .grow(1.)
        .shrink()
        .min_w(0.)
        .children(tray.map(|tray| tray.pl(S6).pt(S10).pb(S6)))
        .children(quotes.map(|quotes| quotes.pt(3.)))
        .child(words);
    let body = row()
        .key(super::composer_key(field_kind))
        .w_full()
        .min_w(0.)
        .items_end()
        .gap(S6)
        .padding(INSET);
    // Where the ask took no more, its Fonso's chat still can.
    let (send, ready, off) = match &chat_button {
        Some(button) => (
            (button.label.as_str(), button.help.as_str()),
            button.ready,
            button.off,
        ),
        None => (send, ready && !off, off),
    };
    let body = box_face(body, shape, p)
        .preserve_focus_on_press(mentions::is_open(s, s.id(), &at))
        .children(attach)
        .child(column)
        .children(crate::voice::microphone(s, &spot, CONTROL))
        .child(send_button(
            which,
            send,
            ready,
            off,
            busy,
            (drawn, fields),
            to_chat,
            p,
        ))
        // ⌘⇧M records a voice message where the box offers one.
        .on_key_preview(move |s: &mut App, ev, tx| {
            if !crate::voice::start_chord(ev) || !crate::voice::offered(s, &spot) {
                return false;
            }
            if !tx.key_repeat() {
                crate::voice::press(s, &spot, tx);
            }
            true
        });
    photos::drop_target(body, ask, target)
}

fn retry_line(busy: ComposerWait, p: &Palette) -> El {
    let words = |value| {
        text(value)
            .font(TextStyle::new(12., REGULAR))
            .color(p.ink_3)
            .wrap()
            .min_w(0.)
    };
    let rest = answer::RETRY_DRAFT;
    let shown = if busy.here() { busy.words(rest) } else { rest };
    let line = if shown == rest {
        words(rest)
    } else {
        // The explanation can wrap on a narrow sheet. Its space still belongs
        // to the retry while the shorter waiting label is shown.
        col()
            .child(words(rest).opacity(0.).a11y_hidden())
            .child(words(shown).absolute(0., 0.))
    };
    line.min_w(0.).grow(1.).shrink()
}

/// A form option as a card of its own, as the phone draws it: white with a
/// hairline while not picked, in the ask's amber while picked (`on`), and
/// lightly filled where the arrow keys stand (`here`).
fn choice_card(base: El, on: bool, here: bool, p: &Palette) -> El {
    base.w_full()
        .gap(S10)
        .px(S12)
        .radius(10.)
        .fill(match (on, here) {
            (true, _) => p.ask_wash,
            (false, true) => p.sheet_2,
            (false, false) => p.sheet,
        })
        .border(1., if on { p.ask_rule } else { p.rule })
        .border_layout()
        .hover_border(if on { p.ask_rule } else { p.rule_2 })
}

/// A form option's tick box (`multi`) or round mark, filled in the ask's
/// orange while `on`. It sits level with the option's first line.
fn mark(multi: bool, on: bool, p: &Palette) -> El {
    let mark = if multi {
        tick_box_in(p, on, true, p.ask_mark)
    } else {
        round_mark_in(p, on, true, p.ask_mark)
    };
    mark.mt(S2)
}

/// Where the arrow keys stand in a form: the question they reached, the
/// row of its options, and whether the person has moved with them yet.
#[derive(Clone, Copy, Default)]
pub(super) struct Reached {
    pub question: usize,
    pub option: usize,
    pub keyed: bool,
}

/// A form's earlier answers and its open questions, each question in its
/// own card with what its field holds now (`picks`, and the words in the
/// drafts of ask `ask`); a question that can't be sent as it stands is
/// marked with why (`marked`), and one the agent changed carries the note
/// `changed` gives it.
#[allow(clippy::too_many_arguments)]
pub(super) fn form_body(
    s: &InWindow,
    ask: &str,
    form: &Form,
    width: f32,
    reached: Reached,
    picks: &[Entered],
    marked: &HashMap<String, String>,
    changed: &dyn Fn(&Question) -> Option<String>,
) -> El {
    let p = &s.palette;
    let earlier = rules::earlier_answers(form);
    let earlier = (!earlier.is_empty()).then(|| {
        card(
            col()
                .w_full()
                .gap(S10)
                .child(label(rules::EARLIER_CAPTION, 11., SEMIBOLD, p.ink_3))
                // Each question on its own line with its answer under it, so
                // a long question never squeezes its answer into a column.
                .children(earlier.into_iter().enumerate().map(|(at, line)| {
                    col()
                        .w_full()
                        .gap(S2)
                        .child(
                            question_box::question_words(
                                s,
                                format!("ask-earlier-{at}-title"),
                                &line.title,
                            )
                            .font(TextStyle::new(12.5, REGULAR))
                            .color(p.ink_3)
                            .wrap(),
                        )
                        .child(
                            (if width < NOTE_BELOW { col() } else { row() })
                                .w_full()
                                .items_start()
                                .gap(S6)
                                .child(
                                    question_box::words(
                                        s,
                                        format!("ask-earlier-{at}-answer"),
                                        &line.answer,
                                    )
                                    .font(TextStyle::new(13.5, SEMIBOLD))
                                    .color(p.ink)
                                    .wrap()
                                    .shrink(),
                                )
                                .children(line.recommended.then(|| {
                                    label(rules::EARLIER_RECOMMENDED, 12.5, REGULAR, p.ink_3)
                                })),
                        )
                })),
            p,
        )
    });
    col()
        .w_full()
        .gap(S12)
        .children(earlier)
        .children(form.questions.iter().enumerate().map(|(index, question)| {
            let mark = marked.get(&question.id).cloned();
            // A question marked as unsendable says only that.
            let note = mark.is_none().then(|| changed(question)).flatten();
            question_card(
                s,
                ask,
                index,
                question,
                width,
                reached,
                picks.get(index),
                mark,
                note,
            )
        }))
}

/// One question of a form, the `index`th, as a card: the question in
/// the question's serif, then its options as rows with a checkbox or a
/// radio and a last row for an answer in the person's own words, a field,
/// or a note that this app can't answer it. What is picked (`picked`)
/// takes the accent and the agent's recommendation is marked; the row the
/// arrow keys reached has a light fill. `marked` is why the question can't
/// be sent as it stands, and `changed` the note a question the agent
/// changed carries.
#[allow(clippy::too_many_arguments)]
fn question_card(
    s: &InWindow,
    ask: &str,
    index: usize,
    question: &Question,
    width: f32,
    reached: Reached,
    picked: Option<&Entered>,
    marked: Option<String>,
    changed: Option<String>,
) -> El {
    let p = &s.palette;
    let here = reached.keyed && reached.question == index;
    let recommended = rules::recommended_ids(question);
    let name = super::field_name(question).unwrap_or_default();
    let control = match &question.kind {
        QuestionKind::Single(options) | QuestionKind::Multi(options) => {
            let multi = matches!(question.kind, QuestionKind::Multi(_));
            let ids: Vec<String> = match picked {
                Some(Entered::Choice(Some(Pick::Option(id)), _)) => vec![id.clone()],
                Some(Entered::Choices(ids, _)) => ids.clone(),
                _ => Vec::new(),
            };
            // The own-words row, after the options: picked for a single
            // choice when chosen, joined to a multiple choice while its
            // field holds text.
            let own_on = match picked {
                Some(Entered::Choice(pick, _)) => *pick == Some(Pick::Own),
                _ => !s.panes.ask_dialog.written(ask, &name).trim().is_empty(),
            };
            let own_here = here && reached.option == options.len();
            let own_row = choice_card(row().center_y().py(S6), own_on, own_here, p)
                .child(
                    el().key(format!("choice-{index}-own"))
                        .role("button")
                        .label(rules::OWN_WORDS)
                        .checked(own_on)
                        .cursor(Cursor::Pointer)
                        .child(mark(multi, own_on, p))
                        .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                            send::choose_own(s, index, tx)
                        }),
                )
                .child(el().grow(1.).shrink().min_w(0.).child(field(
                    s,
                    ask,
                    &form_field(index),
                    &name,
                    rules::OWN_WORDS,
                    (1, 3),
                    Submit::Back(index),
                    index,
                )));
            let own_row = if options.is_empty() {
                form_sight::marked(s, own_row, index, Part::Answer)
            } else {
                own_row
            };
            col()
                .w_full()
                .gap(S8)
                .children(options.iter().enumerate().map(|(at, choice)| {
                    let on = ids.contains(&choice.id);
                    let mut note = recommended.contains(&choice.id).then(|| {
                        label(rules::RECOMMENDED, 11.5, SEMIBOLD, p.ask_mark).wrap_anywhere()
                    });
                    let card = choice_card(
                        row().items_start().py(S10),
                        on,
                        here && reached.option == at,
                        p,
                    )
                    .key(format!("choice-{index}-{at}"))
                    .role("button")
                    .label(alfonso_core::panes::notices_panel::preview_words(
                        &choice.label,
                    ))
                    .checked(on)
                    .cursor(Cursor::Pointer)
                    .child(mark(multi, on, p))
                    .child(
                        col()
                            .grow(1.)
                            .shrink()
                            .min_w(0.)
                            .gap(S2)
                            .child(
                                question_box::question_words(
                                    s,
                                    format!("ask-choice-{index}-{at}-label"),
                                    &choice.label,
                                )
                                .font(TextStyle::new(13.5, SEMIBOLD))
                                .color(p.ink)
                                .wrap_anywhere(),
                            )
                            .children(choice.detail.as_deref().map(|detail| {
                                question_box::words(
                                    s,
                                    format!("ask-choice-{index}-{at}-detail"),
                                    detail,
                                )
                                .font(TextStyle::new(12.5, REGULAR))
                                .color(p.ink_3)
                                .wrap_anywhere()
                            }))
                            .children(note.take_if(|_| width < NOTE_BELOW)),
                    )
                    .children(note)
                    .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                        send::choose(s, tx.window_key(), index, at)
                    });
                    if at == 0 {
                        form_sight::marked(s, card, index, Part::Answer)
                    } else {
                        card
                    }
                }))
                .child(own_row)
        }
        QuestionKind::Number {
            min,
            max,
            step,
            unit,
            ..
        } => form_sight::marked(s, row(), index, Part::Answer)
            .w_full()
            .gap(S8)
            .center_y()
            .child(el().w(120.).child(field(
                s,
                ask,
                &form_field(index),
                &name,
                &alfonso_core::panes::notices_panel::preview_words(&question.title),
                (1, 1),
                Submit::Back(index),
                index,
            )))
            .children(unit.as_deref().map(|unit| {
                question_box::words(s, format!("ask-form-{index}-unit"), unit)
                    .font(TextStyle::new(12.5, REGULAR))
                    .color(p.ink_2)
                    .nowrap()
            }))
            .child(label(
                rules::number_range(*min, *max, *step),
                12.,
                REGULAR,
                p.ink_3,
            )),
        QuestionKind::Text | QuestionKind::LongText => {
            let rows = rules::field_lines(&question.kind);
            // A one-line field gives the keyboard back on Return; a long
            // answer takes new lines.
            let submit = if rows.1 == 1 {
                Submit::Back(index)
            } else {
                Submit::Lines
            };
            let field = field(
                s,
                ask,
                &form_field(index),
                &name,
                &alfonso_core::panes::notices_panel::preview_words(&question.title),
                rows,
                submit,
                index,
            );
            form_sight::marked(s, col().w_full().child(field), index, Part::Answer)
        }
        QuestionKind::Unknown(_) => {
            let note = text(rules::UNANSWERABLE)
                .font(TextStyle::new(12.5, REGULAR))
                .color(p.ink_3)
                .wrap();
            form_sight::marked(s, col().w_full().child(note), index, Part::Answer)
        }
    };
    let body = col()
        .w_full()
        .gap(S10)
        .child({
            let title =
                question_box::question_words(s, format!("ask-form-{index}-title"), &question.title)
                    .font(TextStyle::new(15., SEMIBOLD).family(SERIF))
                    .color(p.ink)
                    .wrap_anywhere();
            form_sight::marked(s, col().w_full().child(title), index, Part::Title)
        })
        .children(question.subtitle.as_deref().map(|subtitle| {
            question_box::words(s, format!("ask-form-{index}-subtitle"), subtitle)
                .font(TextStyle::new(12.5, REGULAR))
                .color(p.ink_3)
                .wrap_anywhere()
        }))
        .child(control)
        .children(marked.clone().map(|reason| {
            text(reason.clone())
                .font(TextStyle::new(12., REGULAR))
                .color(p.danger)
                .wrap()
                .key(format!("form-marked-{index}"))
                .role("label")
                .label(reason)
        }))
        .children(changed.clone().map(|note| {
            label(note.clone(), 12., REGULAR, p.ink)
                .key(format!("form-changed-{index}"))
                .role("label")
                .label(note)
        }));
    let card = card(body, p).key(format!("form-question-{index}"));
    match (&marked, &changed) {
        (Some(_), _) => card.border(1., p.danger).border_layout(),
        (None, Some(_)) => card.border(1., p.picked_rule_strong).border_layout(),
        (None, None) => card,
    }
}

/// A form's answers kept from a send that got no answer back, as they were
/// sent, in place of its questions: sending again sends exactly these.
pub(super) fn kept_form(
    s: &App,
    form: &Form,
    answers: &serde_json::Map<String, serde_json::Value>,
) -> El {
    let p = &s.palette;
    card(
        col()
            .key("retry-form")
            .w_full()
            .gap(S8)
            .children(form.questions.iter().enumerate().map(|(at, question)| {
                let value = answers
                    .get(&question.id)
                    .cloned()
                    .unwrap_or(serde_json::Value::Null);
                col()
                    .w_full()
                    .gap(S4)
                    .child(
                        question_box::question_words(
                            s,
                            format!("ask-kept-{at}-title"),
                            &question.title,
                        )
                        .font(TextStyle::new(12., REGULAR))
                        .color(p.ink_3)
                        .nowrap(),
                    )
                    .child(prose(
                        s,
                        &rules::answered_text(question, &value),
                        13.5,
                        p.ink,
                    ))
            }))
            .child(
                text(answer::RETRY_ANSWERS)
                    .font(TextStyle::new(12., REGULAR))
                    .color(p.ink_3)
                    .wrap(),
            )
            .child(row().child(edit_instead(super::ANSWER, p))),
        p,
    )
}

/// The fill, border and text of what marks a reply that is new to this
/// computer: a blue apart from the accent of what waits on the person.
fn new_tones(p: &Palette) -> (Color, Color, Color) {
    (p.info_wash, p.info_rule, p.info)
}

/// The bubble's key, also used to find the selection inside its text.
pub(super) fn bubble_key(at: usize) -> String {
    format!("ask-bubble-{at}")
}

/// An entry starts at its photos when it carries any, above its bubble.
pub(super) fn entry_key(at: usize) -> String {
    format!("ask-entry-{at}")
}

/// The key of the ticks after the time on entry `at` of the thread.
pub(super) fn ticks_key(at: usize) -> String {
    format!("ask-ticks-{at}")
}

/// How big an entry's time is written, and how high its line is: the
/// default line height of Rune, the UI framework, a quarter more than the
/// size.
pub(super) const TIME_SIZE: f32 = 11.;
const TIME_LINE: f32 = TIME_SIZE * 1.25;
/// How wide and high the ticks after an entry's time are drawn. They stand
/// in a box of the time's line height, so the line keeps its height and the
/// entries under it don't move.
const TICKS: f32 = 16.;

/// When an entry was written, and on the person's own entry the ticks after
/// it: one in the time's grey while the words leave this app, one in the
/// palette's green once Prefrontal has them, and two green once the asking
/// Alfonso's chat has them. The
/// pointer resting on the ticks shows what they say, and a screen reader
/// hears the same words.
fn written(at: usize, line: &ThreadLine, p: &Palette) -> El {
    let time = label(line.at.clone(), TIME_SIZE, REGULAR, p.ink_3);
    let ticks = match &line.ticks {
        Some((ticks, said)) => {
            let glyph = if ticks.count() == 1 {
                &icons::CHECK
            } else {
                &icons::CHECK_CHECK
            };
            let ink = if ticks.green() { p.ok } else { p.ink_4 };
            row().h(TIME_LINE).center_y().child(
                icon(glyph, TICKS, ink)
                    .key(ticks_key(at))
                    .role("img")
                    .label(said.clone())
                    .help(said.clone()),
            )
        }
        // A question of the person's that wasn't taken has no ticks. Their
        // place stays, so its bubble keeps its size when they go or come.
        None if line.mine => el().size(TICKS, TIME_LINE),
        None => return time,
    };
    row().gap(5.).center_y().child(time).child(ticks)
}

/// One entry of the thread as a bubble, the person's on the right and the
/// agent's on the left, each with who wrote it and when, under its photos.
/// `width` is the column's, of which a bubble takes at most 88%.
pub(super) fn bubble(
    s: &InWindow,
    at: usize,
    line: &ThreadLine,
    width: f32,
    photos: Option<El>,
) -> El {
    let p = &s.palette;
    let (fill, rule, ink) = new_tones(p);
    let who = row()
        .gap(S6)
        .child(label(line.who.clone(), 11.5, SEMIBOLD, p.ink_3))
        .children(line.new.then(|| {
            row()
                .key(format!("ask-new-{at}"))
                .px(5.)
                .radius(4.)
                .fill(fill)
                .child(label(rules::NEW, 10., SEMIBOLD, ink))
        }));
    let key = bubble_key(at);
    let max_width = width * 0.88;
    let bubble = col()
        .key(key.clone())
        .max_w(max_width)
        .gap(S4)
        .px(S12)
        .py(9.)
        .radius(12.)
        .fill(if line.mine { p.bubble } else { p.sheet })
        .border(EDGE, if line.new { rule } else { p.rule })
        .border_layout()
        .child(who)
        // Pictures sent alone have no words between who and when.
        .children(
            (photos.is_none() || !line.text.trim().is_empty())
                .then(|| thread_words(s, &line.text, at, max_width - 2. * (S12 + EDGE))),
        )
        .child(written(at, line, p))
        .on_middle_press({
            let key = key.clone();
            let words = line.text.clone();
            move |s: &mut App, tx: &mut rune::Tx| question_box::quote_hit(s, tx, &key, &words)
        });
    let column = col().key(entry_key(at)).w_full().gap(S6);
    let column = if line.mine {
        column.items_end()
    } else {
        column.items_start()
    };
    column
        .on_secondary_press({
            let whole = line.text.clone();
            move |s: &mut App, point, tx| {
                use crate::menu::{Item, Opened};
                use alfonso_core::menus::{self, TextAction, TextTarget};
                let Some(super::Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog
                else {
                    return;
                };
                let ask = opened.id.clone();
                let selected = question_box::selected_in(tx, &key);
                let rows = menus::text(
                    TextTarget::Message,
                    selected.is_some(),
                    super::question_box::offers_quote(s, tx.window_key()),
                );
                Opened::show_at(s, tx, point, "Message commands", rows, |action| {
                    let label = action.label();
                    match action {
                        TextAction::Copy => {
                            Item::copy(label, selected.clone().expect("selected text"))
                        }
                        TextAction::CopyMessage => Item::copy(label, whole.clone()),
                        TextAction::Quote => super::question_box::quote_item(
                            &ask,
                            action,
                            selected.clone().expect("selected text"),
                        ),
                        TextAction::QuoteMessage => {
                            super::question_box::quote_item(&ask, action, whole.clone())
                        }
                        _ => unreachable!("ask thread menu command"),
                    }
                });
                if selected.is_some() {
                    tx.clear_text_selection();
                }
            }
        })
        .children(photos)
        .child(bubble)
}

const CHIP_INSET: f32 = 8.;
const CHIP_GAP: f32 = 6.;
const CHIP_TILE: f32 = 16.;
const CHIP_NAME_LIMIT: f32 = 180.;
const CHIP_NAME_SIZE: f32 = 12.;
const REVISION_SIZE: f32 = 11.5;

pub(super) fn chip_face(p: &Palette) -> El {
    row()
        .gap(CHIP_GAP)
        .px(CHIP_INSET)
        .py(S4)
        .radius(8.)
        .fill(p.sheet_3)
        .center_y()
}

/// A file's chip face led by its kind's small tile, as the pinned strip
/// draws it, so a document and a picture look different in the thread too.
pub(super) fn file_chip(kind: Kind, tile_key: String, p: &Palette) -> El {
    chip_face(p).child(
        super::super::artifacts::tile::sized_file_tile(kind, p, CHIP_TILE, 4., 11.)
            .key(tile_key)
            .min_w(CHIP_TILE),
    )
}

fn revision_style(mark: &str, p: &Palette) -> (f32, Color) {
    if rules::revision_unseen(mark) {
        (SEMIBOLD, p.ink)
    } else {
        (REGULAR, p.ink_3)
    }
}

/// The one mark a chip has room for: that notes on the file were answered, or
/// else that it was revised.
fn chip_mark(shown: &rules::AttachmentRow, answered: bool) -> Option<&'static str> {
    if answered {
        Some(file_news::ANSWERED_CHIP)
    } else {
        shown.revised
    }
}

/// Natural width of the chip as drawn, capping its name but not its mark.
pub(super) fn attachment_chip_width(
    shown: &rules::AttachmentRow,
    answered: bool,
    p: &Palette,
) -> f32 {
    let measure =
        |words, size, weight| rune::text::measure(words, &[], TextStyle::new(size, weight), None).0;
    let name = measure(shown.title.as_str(), CHIP_NAME_SIZE, REGULAR).min(CHIP_NAME_LIMIT);
    let mark = chip_mark(shown, answered).map_or(0., |mark| {
        CHIP_GAP + measure(mark, REVISION_SIZE, revision_style(mark, p).0)
    });
    2. * CHIP_INSET + CHIP_TILE + CHIP_GAP + name + mark
}

pub(super) fn attachment_chip(
    at: usize,
    shown: rules::AttachmentRow,
    answered: bool,
    width: f32,
    p: &Palette,
) -> El {
    let mark = chip_mark(&shown, answered);
    let spoken = if answered {
        format!("{} \u{b7} {}", shown.label, file_news::ANSWERED_CHIP)
    } else {
        shown.label
    };
    let chip = chip_face(p)
        .key(format!("ask-pinned-file-{at}"))
        .role("button")
        .label(spoken)
        .w(width)
        .min_w(0.)
        .hover(p.sheet_2)
        .child(
            super::super::artifacts::tile::sized_file_tile(shown.kind, p, CHIP_TILE, 4., 11.)
                .key(format!("ask-pinned-tile-{at}"))
                .min_w(CHIP_TILE),
        )
        .child(
            label(shown.title, CHIP_NAME_SIZE, REGULAR, p.ink_2)
                .max_w(CHIP_NAME_LIMIT)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(mark.map(|mark| {
            let (weight, ink) = revision_style(mark, p);
            label(mark, REVISION_SIZE, weight, ink)
        }));
    attachment_controls(chip, at, false)
}

pub(super) fn more_chip_width(words: &str) -> f32 {
    2. * CHIP_INSET
        + rune::text::measure(words, &[], TextStyle::new(CHIP_NAME_SIZE, REGULAR), None).0
}

pub(super) fn more_chip(words: String, p: &Palette) -> El {
    chip_face(p).child(label(words, CHIP_NAME_SIZE, REGULAR, p.ink_2))
}

pub(super) const LOOSE_ANSWER: &str = "ask-loose-answer";
pub(super) const LOOSE_CHIP: &str = "ask-pinned-loose-answer";

fn opens_loose(control: El, answer: &LooseAnswer<'_>, words: String, can_open: bool) -> El {
    let Some(artifact) = answer.review.artifact.clone().filter(|_| can_open) else {
        return control;
    };
    let review = answer.review.id.clone();
    ui::pressable(
        control
            .role("button")
            .label(words)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer),
        move |s, tx| super::read_loose(s, &review, &artifact, tx),
    )
}

pub(super) fn loose_chip_width(answer: &LooseAnswer<'_>) -> f32 {
    let weight = if answer.is_new { SEMIBOLD } else { REGULAR };
    2. * CHIP_INSET
        + rune::text::measure(
            file_news::ANSWERED_CHIP,
            &[],
            TextStyle::new(REVISION_SIZE, weight),
            None,
        )
        .0
}

pub(super) fn loose_chip(
    answer: &LooseAnswer<'_>,
    words: String,
    can_open: bool,
    width: f32,
    p: &Palette,
) -> El {
    let (weight, ink) = if answer.is_new {
        (SEMIBOLD, p.info)
    } else {
        (REGULAR, p.ink_3)
    };
    let chip = chip_face(p).key(LOOSE_CHIP).w(width).min_w(0.).child(
        label(file_news::ANSWERED_CHIP, REVISION_SIZE, weight, ink)
            .min_w(0.)
            .shrink()
            .truncate(),
    );
    opens_loose(chip, answer, words, can_open)
}

/// `line`, whose words open the copy `earlier` of the file at `at`. It is as wide
/// as its words, so a press beside them opens the file the question carries now.
fn opens_earlier(
    line: El,
    (at, attachment, words): (usize, &Attachment, &str),
    earlier: String,
) -> El {
    line.self_start()
        .role("button")
        .label(open_earlier_label(&attachment.title, words))
        .focusable(true)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut rune::Tx| {
            super::read_earlier(s, at, earlier.clone(), tx);
        })
}

fn answer_mark(words: String, p: &Palette) -> El {
    row()
        .self_start()
        .px(S6)
        .radius(RADIUS_CHIP)
        .fill(p.info_wash)
        .min_w(0.)
        .shrink()
        .child(
            label(words, REVISION_SIZE, SEMIBOLD, p.info)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
}

pub(super) fn loose_answer_row(
    answer: &LooseAnswer<'_>,
    name: &str,
    can_open: bool,
    divided: bool,
    p: &Palette,
) -> El {
    let words = answer.words(name);
    let status = if answer.is_new {
        answer_mark(words.clone(), p).key("ask-loose-answer-new")
    } else {
        label(words.clone(), REVISION_SIZE, REGULAR, p.ink_3)
            .min_w(0.)
            .shrink()
            .truncate()
    };
    let mut row = row()
        .key(LOOSE_ANSWER)
        .w_full()
        .gap(S12)
        .py(S10)
        .center_y()
        .radius(RADIUS_CARD)
        .child(file_tile(Kind::Markdown, p))
        .child(col().grow(1.).shrink().min_w(0.).child(status));
    if answer.review.artifact.is_some() && can_open {
        row = row.child(attachment_arrow(false, p));
    }
    if divided {
        row = row.border_sides([1., 0., 0., 0.], p.rule).border_layout();
    }
    opens_loose(row, answer, words, can_open)
}

/// A file opens beside the question; a link opens where it leads. `notes` is
/// what the row says of the person's notes, with the earlier copy that its
/// words about one open, when they do. `answered` says that the Fonso
/// answered notes, and opens the copy they are on in the same way.
pub(super) fn attachment_row(
    (at, attachment, last): (usize, &Attachment, Option<&str>),
    (notes, earlier): &(RowWords, Option<String>),
    answered: Option<Answered>,
    zone: alfonso_core::clock::Zone,
    p: &Palette,
) -> El {
    let shown = rules::attachment_row(attachment, last, zone);
    let link = shown.link.is_some();
    let mut words = col()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .gap(S2)
        .child(label(shown.title, 13.5, REGULAR, p.ink).truncate())
        .child(
            // The notes stand in the line that is there anyway, so sending
            // them moves no row; the file's own facts give way to them.
            row()
                .w_full()
                .min_w(0.)
                .child(
                    label(shown.detail.clone(), 11.5, REGULAR, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                        .help_when_truncated(shown.detail),
                )
                .children(notes.unsent.as_ref().map(|unsent| {
                    label(format!(" \u{b7} {unsent}"), META.size, META.weight, p.ink)
                        .key(format!("attachment-{at}-notes"))
                })),
        )
        .children(notes.stays.as_ref().map(|stays| {
            text(stays.clone())
                .font(META)
                .color(p.ink_3)
                .wrap()
                .key(format!("attachment-{at}-notes-stay"))
        }))
        .children(notes.earlier.as_ref().map(|words| {
            let key = format!("attachment-{at}-notes-earlier");
            let line = text(words.clone()).font(META).wrap().key(key);
            match earlier.clone() {
                None => line.color(p.ink_3),
                Some(earlier) => opens_earlier(line.color(p.ink), (at, attachment, words), earlier),
            }
        }));
    let mut spoken = notes.spoken(shown.label.clone());
    if let Some(answered) = answered {
        spoken = format!("{spoken} \u{b7} {}", answered.words);
        let key = format!("attachment-{at}-answered");
        // The mark that the ask's card in a list has for the same news.
        let mark = answer_mark(answered.words.clone(), p).key(key);
        words = words.child(match answered.earlier {
            None => mark,
            Some(earlier) => opens_earlier(mark, (at, attachment, &answered.words), earlier),
        });
    }
    if let Some(mark) = shown.revised {
        let (weight, ink) = revision_style(mark, p);
        words = words.child(label(mark, REVISION_SIZE, weight, ink));
    }
    let row = row()
        .key(format!("attachment-{at}"))
        .role(if link { "link" } else { "button" })
        .label(spoken)
        .w_full()
        .gap(S12)
        .py(S10)
        .center_y()
        .radius(RADIUS_CARD)
        .child(file_tile(shown.kind, p))
        .child(words)
        .child(attachment_arrow(link, p));
    let row = attachment_controls(row, at, link);
    if at > 0 {
        row.border_sides([1., 0., 0., 0.], p.rule).border_layout()
    } else {
        row
    }
}

fn attachment_arrow(link: bool, p: &Palette) -> El {
    icon(
        if link {
            &icons::EXTERNAL_LINK
        } else {
            &icons::CHEVRON_RIGHT
        },
        13.,
        p.ink_3,
    )
}

fn attachment_controls(row: El, at: usize, link: bool) -> El {
    let row = row
        .cursor(Cursor::Pointer)
        .focusable(true)
        .keyboard_focus_only()
        .on_press(move |s: &mut App, tx: &mut rune::Tx| super::press_attachment(s, at, tx));
    use alfonso_core::panes::document::{self, FileCommand};
    if link {
        row
    } else {
        row.on_secondary_press(move |s: &mut App, point, tx| {
            use crate::menu::{Item, Opened};
            use alfonso_core::menus::Row;
            let items = [
                Row::Command(FileCommand::OpenIn),
                Row::Command(FileCommand::OpenInDefaultApp),
                Row::Command(FileCommand::ShowInFolder),
                Row::Separator,
                Row::Command(FileCommand::CopyPath),
            ];
            Opened::show_at(s, tx, point, "File commands", items, |command| {
                let words = match command.shortcut() {
                    Some(key) => format!("{}  {key}", command.label()),
                    None => "Show in folder".into(),
                };
                Item::action(words, move |s, tx| {
                    super::attachment_command(s, at, command, tx)
                })
            });
        })
        .on_key(move |s: &mut App, ev, tx| {
            if !ev.mods.cmd {
                return false;
            }
            let letter = match &ev.key {
                rune::Key::Text(letter) => letter.to_ascii_lowercase(),
                rune::Key::Command(letter) => letter.to_ascii_lowercase().to_string(),
                _ => return false,
            };
            let Some(command) = document::file_key(&letter, ev.mods.alt, ev.mods.shift) else {
                return false;
            };
            if !tx.key_repeat() {
                super::attachment_command(s, at, command, tx);
            }
            true
        })
    }
}

/// The tile beside a file's name, as the Artifacts list draws it.
fn file_tile(kind: Kind, p: &Palette) -> El {
    super::super::artifacts::tile::file_tile(kind, p)
}

/// How a closed ask ended ([`rules::outcome`]), in a card of its own.
pub(super) fn outcome(
    s: &InWindow,
    ask: &Ask,
    outcome: rules::Outcome,
    tint: Color,
    width: f32,
) -> El {
    let p = &s.palette;
    let (glyph, colour) = match outcome.mark {
        OutcomeMark::Answered => (&icons::CIRCLE_CHECK, tint),
        OutcomeMark::Dismissed | OutcomeMark::Cancelled => (&icons::CIRCLE_X, p.ink_3),
        OutcomeMark::Proceeded => (&icons::CLOCK, p.ink_3),
    };
    let head = row()
        .gap(S6)
        .center_y()
        .child(icon(glyph, 15., colour))
        .child(label(outcome.head, 13.5, SEMIBOLD, p.ink));
    let lines = outcome.lines.into_iter().map(|line| match line {
        OutcomeLine::Labelled {
            key,
            label: name,
            text,
        } => col()
            .key(format!("ask-outcome-{key}"))
            .w_full()
            .gap(3.)
            .child(label(name, 12., REGULAR, p.ink_3))
            .child(prose(s, &text, 13.5, p.ink)),
        OutcomeLine::Quiet { key, text } => label(text, 12.5, REGULAR, p.ink_2)
            .key(format!("ask-outcome-{key}"))
            .wrap(),
        OutcomeLine::Photos => super::thread_photos::stored_row(
            s,
            ask,
            &ask.answer_attachments,
            "outcome",
            width - 30.,
        ),
    });
    section(
        rules::OUTCOME_CAPTION,
        card(
            col()
                .key("ask-outcome")
                .w_full()
                .gap(S10)
                .child(head)
                .children(lines),
            p,
        ),
        p,
    )
}

/// The control that dismisses the ask, in the danger colour as an action
/// that ends it without an answer. A first press readies it (`armed`), and
/// its words ask for the second. It is turned off, and takes no press, while
/// `withheld`: the computer that lists the question can't check its
/// revision, and the foot says so.
pub(super) fn dismiss(s: &InWindow, armed: bool, withheld: bool, waiting: bool) -> FootAction {
    if withheld {
        use crate::ui::action::{self, Size};
        let label = rules::dismiss_label(false);
        let glyph = Some(&icons::CIRCLE_X);
        let width = action::draw(
            &s.palette,
            label,
            Weight::PlainDanger,
            Size::Form,
            glyph,
            240.,
        )
        .1;
        let control = action::with_icon(
            &s.palette,
            label,
            Weight::PlainDanger,
            Size::Form,
            glyph,
            false,
        );
        return FootAction::fixed(control.key(send::DISMISS), width);
    }
    // The question as drawn ([`Drawn`]): a press begun on it never
    // dismisses one listed in its place since.
    let drawn = Drawn::of(s, s.id(), check::Kind::Dismiss, &[], None);
    let parent = Drawn::parent(drawn.as_ref(), send::DISMISS);
    foot_action_with_icon(
        s,
        send::DISMISS,
        rules::dismiss_label(armed),
        if armed {
            Weight::Danger
        } else {
            Weight::PlainDanger
        },
        Some(&icons::CIRCLE_X),
    )
    .bind(|button| {
        let button = button
            .help(rules::DISMISS_TIP)
            .focusable(true)
            .keyboard_focus_only();
        if waiting {
            return action::dim_waiting(button);
        }
        button
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                let here = tx.window_key();
                if !Drawn::still(drawn.as_ref(), s, here, (check::Kind::Dismiss, &[], None)) {
                    return;
                }
                let press = s.press_kind(send::DISMISS, tx);
                send::dismiss(s, press, tx);
            })
    })
    .bind(|control| row().key(parent).child(control))
}

/// The form's main action, which names the notes that go with the answers
/// (`notes`) and says when they are on their way.
/// Photos still being prepared don't change it: a press then says why it
/// waits (`send::send_form`).
pub(super) fn send_answers(s: &InWindow, busy: bool, notes: Waiting) -> FootAction {
    let (words, width) = if busy {
        (answer::SENDING.to_owned(), 0.)
    } else {
        form_sight::button_words(s, with_notes(rules::SEND_ANSWERS, notes))
    };
    // Until the last question was in sight, a press reads on instead.
    let reads = !busy && form_sight::left(s, s.id()).is_some();
    let weight = if busy {
        Weight::Preparing
    } else {
        Weight::Primary
    };
    // What it sends as drawn, the words of every field of the form included
    // ([`Drawn`]).
    let fields = match &*s.windows.get(s.id()).dialog {
        Some(super::Dialog::Ask(opened)) => send::form_fields(opened),
        _ => Vec::new(),
    };
    let drawn = Drawn::of(s, s.id(), check::Kind::Form, &fields, None);
    let mut parent = Drawn::parent(drawn.as_ref(), send::SEND_ANSWERS);
    if reads {
        // A press that began on "3 more questions" must not end on Send.
        parent.push_str("-reads");
    }
    let (control, drawn_width) = crate::ui::action::draw(
        &s.palette,
        &words,
        weight,
        crate::ui::action::Size::Form,
        None,
        form_sight::WIDEST,
    );
    let width = width.max(drawn_width);
    let control = control
        .key(send::SEND_ANSWERS)
        .min_w(width)
        .justify_center();
    FootAction::fixed(control, width)
        .bind(|button| {
            let button = if reads {
                button.help(rules::READ_ON_TIP)
            } else {
                button.help(rules::send_answers_tip(cfg!(target_os = "macos")))
            };
            if busy {
                button.disabled(true)
            } else {
                button
                    .focusable(true)
                    .keyboard_focus_only()
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                        let here = tx.window_key();
                        if !Drawn::still(
                            drawn.as_ref(),
                            s,
                            here,
                            (check::Kind::Form, &fields, None),
                        ) {
                            return;
                        }
                        // Every click reads on, the second of a double click
                        // too. It is counted all the same, so that a quick
                        // row of them doesn't end in sending the form.
                        let press = s.press_kind(send::SEND_ANSWERS, tx);
                        if reads {
                            form_sight::reads_on(s, tx);
                        } else {
                            send::send_form(s, press, tx);
                        }
                    })
            }
        })
        .bind(|control| row().key(parent).child(control))
}
