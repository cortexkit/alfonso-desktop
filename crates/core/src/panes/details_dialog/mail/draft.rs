use regex::RegexBuilder;
use unicode_normalization::UnicodeNormalization as _;

use super::Limits;

pub const FROM: &str = "From";
pub const SUBJECT: &str = "Subject contains";
pub const ADD_ADDRESS: &str = "Add an address";
pub const ADD_RULE: &str = "Add a rule";
const ADDRESS_LENGTH: usize = 100;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rule {
    pub from: Vec<String>,
    pub subject: Option<String>,
}

impl Rule {
    pub fn applies(&self, from: &str, subject: &str) -> bool {
        (self.from.is_empty()
            || self
                .from
                .iter()
                .any(|address| address.eq_ignore_ascii_case(from)))
            && self.subject.as_ref().is_none_or(|needle| {
                let literal = regex::escape(&needle.nfc().collect::<String>());
                RegexBuilder::new(&literal)
                    .case_insensitive(true)
                    .build()
                    .is_ok_and(|matcher| matcher.is_match(&subject.nfc().collect::<String>()))
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    From,
    Subject,
}

impl Field {
    pub fn name(self) -> &'static str {
        match self {
            Self::From => FROM,
            Self::Subject => SUBJECT,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invalid {
    From,
    TooMany(usize),
    SubjectTooLong(usize),
}

impl Invalid {
    pub fn words(self) -> String {
        match self {
            Self::From => "Enter one email address, up to 100 characters.".into(),
            Self::TooMany(limit) => format!("At most {limit} addresses."),
            Self::SubjectTooLong(limit) => format!("At most {limit} characters."),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    pub from: Option<Vec<String>>,
    pub typed_from: String,
    pub subject: Option<String>,
}

impl Draft {
    pub fn new(rule: &Rule) -> Self {
        Self {
            from: (!rule.from.is_empty()).then(|| rule.from.clone()),
            subject: rule.subject.clone(),
            typed_from: String::new(),
        }
    }

    pub fn missing(&self) -> impl Iterator<Item = Field> {
        [
            self.from.is_none().then_some(Field::From),
            self.subject.is_none().then_some(Field::Subject),
        ]
        .into_iter()
        .flatten()
    }

    pub fn add(&mut self, field: Field) {
        match field {
            Field::From => {
                self.from.get_or_insert_default();
            }
            Field::Subject => {
                self.subject.get_or_insert_default();
            }
        }
    }

    pub fn remove(&mut self, field: Field) {
        match field {
            Field::From => {
                self.from = None;
                self.typed_from.clear();
            }
            Field::Subject => self.subject = None,
        }
    }

    pub fn typed(&mut self, value: &str, limits: Limits) {
        self.typed_from = value.to_owned();
        if split(value).len() > 1 {
            self.make_chips(limits);
        }
    }

    /// Valid entries become chips even when a paste included an invalid one.
    /// Keep the rejected text in the field so it can be corrected.
    pub fn make_chips(&mut self, limits: Limits) {
        let Some(chips) = self.from.as_mut() else {
            return;
        };
        let mut rejected = Vec::new();
        for item in split(&self.typed_from)
            .into_iter()
            .map(str::trim)
            .filter(|item| !item.is_empty())
        {
            let Some(address) = bare(item) else {
                rejected.push(item);
                continue;
            };
            if chips.iter().any(|chip| chip.eq_ignore_ascii_case(address)) {
                continue;
            }
            if limits.from.is_some_and(|max| chips.len() >= max) {
                rejected.push(item);
            } else {
                chips.push(address.to_owned());
            }
        }
        self.typed_from = rejected.join(", ");
    }

    pub fn preview(&self) -> Rule {
        Rule {
            from: self.from.clone().unwrap_or_default(),
            subject: self
                .subject
                .as_ref()
                .filter(|value| !value.is_empty())
                .cloned(),
        }
    }

    pub fn dirty(&self, saved: &Rule) -> bool {
        self.preview() != *saved || !self.typed_from.trim().is_empty()
    }

    pub fn issue(&self, field: Field, limits: Limits) -> Option<Invalid> {
        match field {
            Field::From => {
                let typed = self.typed_from.trim();
                if let Some(max) = limits.from
                    && self.from.as_ref().is_some_and(|chips| chips.len() >= max)
                {
                    return Some(Invalid::TooMany(max));
                }
                (!typed.is_empty() && bare(typed).is_none()).then_some(Invalid::From)
            }
            Field::Subject => limits
                .subject
                .filter(|max| {
                    self.subject
                        .as_ref()
                        .is_some_and(|text| text.chars().count() > *max)
                })
                .map(Invalid::SubjectTooLong),
        }
    }

    pub fn rule(&self, limits: Limits) -> Option<Rule> {
        let rule = self.preview();
        (self.typed_from.trim().is_empty()
            && limits.from.is_none_or(|max| rule.from.len() <= max)
            && self.issue(Field::Subject, limits).is_none())
        .then_some(rule)
    }
}

fn split(input: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let (mut angles, mut quoted, mut escaped) = (false, false, false);
    for (at, ch) in input.char_indices() {
        match ch {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' if !angles => quoted = !quoted,
            '<' if !quoted => angles = true,
            '>' if !quoted => angles = false,
            ',' | '\n' | '\r' if !quoted && !angles => {
                parts.push(&input[start..at]);
                start = at + ch.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&input[start..]);
    parts
}

fn bare(typed: &str) -> Option<&str> {
    let address = match typed.split_once('<') {
        Some((_, address)) => address.strip_suffix('>')?.trim(),
        None => typed,
    };
    if address.len() > ADDRESS_LENGTH
        || !address
            .bytes()
            .all(|ch| ch.is_ascii_graphic() && !matches!(ch, b'<' | b'>' | b'*'))
    {
        return None;
    }
    let (before, after) = address.split_once('@')?;
    (!before.is_empty() && !after.is_empty() && !after.contains('@')).then_some(address)
}
