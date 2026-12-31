//! Names the parts of a tool permission that its visible words do not name.

use card_words::said::{self, Allowed, Shown, Text};

use crate::paths;
use crate::visible_text::{folder_exact, shows};
use crate::wire::consent::{Card, folder_choice::SUGGESTED};

use super::{Choice, ChoiceState, Question, Section, Sheet};

/// Everything a yes would allow that the card doesn't name.
#[derive(Debug, PartialEq, Eq)]
pub struct LeftOut {
    pub heading: &'static str,
    pub values: Vec<String>,
}

/// The heading when no text of the card says anything of the values below it.
const ALSO: &str = "This request also covers";
/// The heading when the card has a part of one, such as the short name of a
/// file whose whole path stands below: that is nothing further.
const COVERS: &str = "This request covers";

impl Sheet<'_> {
    /// What to draw below the question, after deciding which answers show.
    pub fn left_out(&self, card: &Card) -> Option<LeftOut> {
        let tool = card
            .tool_permission
            .as_deref()
            .filter(|_| card.state == "pending")?;
        let allowed = Allowed {
            command: tool.command.as_deref(),
            paths: tool.paths.iter().flatten().map(String::as_str).collect(),
            pattern: tool.pattern.as_deref().filter(|_| {
                card.options
                    .iter()
                    .any(|option| option.id == SUGGESTED && option.effect == "grant")
            }),
            home: tool.home.as_deref(),
        };
        let mut shown = Shown::default();
        question(&mut shown.question, &self.question);
        for section in &self.sections {
            match section {
                Section::Text { text, fold, .. }
                    if fold.as_ref().is_none_or(|fold| fold.limit.is_none()) =>
                {
                    shown.question.extend(filed(text));
                }
                Section::Preview { text, .. } => shown.question.extend(filed(text)),
                _ => {}
            }
        }
        if let Some(details) = &self.details {
            let folded = details.facts.iter().filter(|_| details.open);
            for (name, value) in details.in_sight.iter().chain(folded).copied() {
                shown.rows.extend(filed(value));
                if name == "Covers"
                    && let Some(folder) = value.strip_suffix(" and everything in it")
                    && (paths::root(folder).is_some() || folder.starts_with("~/"))
                {
                    shown.rows.extend(filed(folder));
                }
            }
        }
        let danger = self.foot.danger.iter().filter(|danger| danger.open);
        let buttons = self
            .foot
            .ordinary
            .iter()
            .chain(danger.flat_map(|danger| &danger.choices));
        for choice in buttons {
            button(&mut shown.buttons, choice, card);
        }
        let left = said::left_out(&allowed, &shown);
        if left == said::LeftOut::default() {
            return None;
        }
        let heading = if said::says_a_part(&left, &shown) {
            COVERS
        } else {
            ALSO
        };
        let values = (left.command.into_iter())
            .chain(left.paths)
            .chain(left.pattern)
            .map(folder_exact)
            .collect();
        Some(LeftOut { heading, values })
    }
}

fn question<'a>(texts: &mut Vec<Text<'a>>, question: &'a Question<'_>) {
    texts.extend(
        [
            question.title,
            Some(question.prompt),
            question.body,
            question.target.as_ref().map(|(label, _)| label.as_ref()),
            question.module.as_deref(),
            question.extra,
            question.quiet,
            question.explanation,
        ]
        .into_iter()
        .flatten()
        .chain(question.warnings.iter().map(String::as_str))
        .filter_map(filed),
    );
}

fn button<'a>(texts: &mut Vec<Text<'a>>, choice: &'a Choice<'_>, card: &'a Card) {
    if choice.option.id.as_deref() == Some(SUGGESTED)
        && let Some((operation, chooser)) = card.folder_choices()
    {
        texts.push(Text::Filed(operation.title()));
        // The wrapped pieces name every selectable prefix. The old labels
        // are not drawn, and the short coverage lines can be truncated.
        for piece in chooser.pieces.iter().filter(|piece| piece.choice.is_some()) {
            texts.extend(filed(&piece.folder));
        }
        return;
    }
    if !matches!(choice.state, ChoiceState::Sending) {
        texts.extend(filed(&choice.label));
    }
    if let Some(under) = choice
        .lasting
        .as_ref()
        .filter(|under| under.reason || choice.wait.is_none())
    {
        texts.extend(under.lines.iter().filter_map(|line| filed(line)));
    } else if let Some(detail) = choice.wait.as_deref().or(choice.option.detail.as_deref()) {
        texts.extend(filed(detail));
    }
}

fn filed(text: &str) -> Option<Text<'_>> {
    // Text containing a hidden character is not an exact visible name.
    text.chars()
        .all(|ch| ch == '\n' || shows(ch))
        .then_some(Text::Filed(text))
}
