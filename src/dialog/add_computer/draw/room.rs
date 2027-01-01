use alfonso_core::panes::computers::add_computer::{Ground, Page, Text, clock_text, words};
use chrono::TimeZone;
use sentences::Language;

use super::WARNING_TEXT;
use crate::ui::scale::{BODY, BORDER_LINE, S4, S10, S16};

pub(super) struct Room {
    pub card: f32,
    pub below: f32,
}

pub(super) fn height(lines: &[String], width: f32) -> f32 {
    let text: f32 = lines.iter().map(|line| paragraph(line, BODY, width)).sum();
    text + S4 * lines.len().saturating_sub(1) as f32
}

fn paragraph(line: &str, style: rune::TextStyle, width: f32) -> f32 {
    rune::text::measure_lines(line, style, Some(width.max(1.))).len() as f32 * style.line_height
}

/// Reserve room against the original question, not the current step. The
/// service can add link problems to the end of Done; those scroll in place.
pub(super) fn of(question: &Page, clock: &words::Clock<'_, impl TimeZone>, width: f32) -> Room {
    let width = width - 2. * S16;
    let words_of = |page: &Page| words::page(Language::English, page, clock);
    let render = |line: &sentences::Sentence| clock_text(line, clock.zone);
    let measured = |lines: &[sentences::Sentence], width| {
        height(&lines.iter().map(render).collect::<Vec<_>>(), width)
    };
    let warning = question.ground == Ground::Warning;
    let inset = if warning {
        2. * (S10 + BORDER_LINE)
    } else {
        0.
    };
    let original = words_of(question);
    let strong = original.strong.as_ref().map_or(0., |line| {
        paragraph(&render(line), WARNING_TEXT, width - inset) + S4
    });
    let mut card = inset + strong + measured(&original.texts, width - inset);
    let mut below = measured(&original.below, width);

    let mut preview = question.clone();
    preview.strong = None;
    preview.texts = vec![Text::AlmostDone];
    card = card.max(inset + measured(&words_of(&preview).texts, width - inset));
    for text in [Text::PressContinue, Text::PressContinueOnly] {
        preview.texts[0] = text;
        card = card.max(measured(&words_of(&preview).texts, width));
    }

    if warning {
        for line in &mut preview.below {
            if let Text::LetInLater { can_remove } = *line {
                *line = Text::WorksFrom {
                    at: clock.now,
                    can_remove,
                    others: true,
                };
            }
        }
        below = below.max(measured(&words_of(&preview).below, width));
    }
    Room { card, below }
}
