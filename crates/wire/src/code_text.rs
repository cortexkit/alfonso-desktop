//! Marks code for display without changing the value used by the operation.

use icu_properties::props::{DefaultIgnorableCodePoint, GeneralCategory, NoncharacterCodePoint};
use icu_properties::{CodePointMapData, CodePointSetData};

pub fn is_invisible(ch: char) -> bool {
    use GeneralCategory as Gc;
    // Bidi controls are format characters, so they are covered here too.
    CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(ch)
        || matches!(
            CodePointMapData::<Gc>::new().get(ch),
            Gc::Control | Gc::Format | Gc::LineSeparator | Gc::ParagraphSeparator
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Plain,
    Underline,
    CodePoint,
    Tab,
    TrailingSpace,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub text: String,
    pub mark: Mark,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeLine(pub Vec<Token>);

impl CodeLine {
    pub fn read(line: &str, command: bool) -> Self {
        use GeneralCategory as Gc;
        let categories = CodePointMapData::<Gc>::new();
        let noncharacters = CodePointSetData::new::<NoncharacterCodePoint>();
        let trailing = line.trim_end_matches(' ').len();
        let mut tokens: Vec<Token> = Vec::new();
        let mut marks_remaining = 0;
        for (byte, ch) in line.char_indices() {
            let category = categories.get(ch);
            let combining = matches!(
                category,
                Gc::NonspacingMark | Gc::SpacingMark | Gc::EnclosingMark
            );
            let unsafe_scalar = is_invisible(ch)
                || noncharacters.contains(ch)
                || ch == '\u{2800}'
                || matches!(category, Gc::PrivateUse | Gc::Unassigned)
                || (category == Gc::SpaceSeparator && ch != ' ');
            if !unsafe_scalar && combining && marks_remaining > 0 {
                let token = tokens
                    .last_mut()
                    .expect("only a letter or number accepts a mark");
                token.text.push(ch);
                token.mark = Mark::Underline;
                marks_remaining -= 1;
                continue;
            }
            marks_remaining = 0;
            let (text, mark) = if command && ch == '\t' {
                ("→".into(), Mark::Tab)
            } else if unsafe_scalar || combining {
                (format!("⟨U+{:04X}⟩", u32::from(ch)), Mark::CodePoint)
            } else if command && ch == ' ' && byte >= trailing {
                ("·".into(), Mark::TrailingSpace)
            } else if ch.is_ascii() {
                marks_remaining = if ch.is_ascii_alphanumeric() { 2 } else { 0 };
                (ch.to_string(), Mark::Plain)
            } else {
                if matches!(
                    category,
                    Gc::LowercaseLetter
                        | Gc::UppercaseLetter
                        | Gc::TitlecaseLetter
                        | Gc::ModifierLetter
                        | Gc::OtherLetter
                        | Gc::DecimalNumber
                        | Gc::LetterNumber
                        | Gc::OtherNumber
                ) {
                    marks_remaining = 2;
                }
                (ch.to_string(), Mark::Underline)
            };
            tokens.push(Token { text, mark });
        }
        Self(tokens)
    }

    pub fn has(&self, mark: Mark) -> bool {
        self.0.iter().any(|token| token.mark == mark)
    }
}
