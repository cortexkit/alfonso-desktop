//! `ck auth github-app relay-retry --json` writes exactly one terminal line.
//! It has no progress or browser events and cannot create a GitHub App.

use serde::Deserialize;

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Refused(String),
    NeedsUpdate,
    Unknown,
}

#[derive(Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
enum Terminal {
    Done {
        slug: String,
    },
    Refused {
        code: String,
        #[serde(rename = "message")]
        _message: String,
    },
}

#[derive(Default)]
pub struct Reader {
    terminal: Option<Terminal>,
    invalid: bool,
}

impl Reader {
    /// False means the program did not follow the one-line contract.
    pub fn push(&mut self, line: &[u8]) -> bool {
        if self.terminal.is_some() || self.invalid {
            self.invalid = true;
            return false;
        }
        self.terminal = serde_json::from_slice(line).ok();
        self.invalid = self.terminal.is_none();
        !self.invalid
    }

    pub fn finish(self, slug: &str, status: Option<i32>) -> Outcome {
        if self.invalid {
            return Outcome::Unknown;
        }
        match (self.terminal, status) {
            (Some(Terminal::Done { slug: named }), Some(0))
                if named == slug && super::valid_slug(&named) =>
            {
                Outcome::Done
            }
            (Some(Terminal::Refused { code, .. }), Some(exit)) if exit != 0 && !code.is_empty() => {
                Outcome::Refused(code)
            }
            (None, Some(_)) => Outcome::NeedsUpdate,
            _ => Outcome::Unknown,
        }
    }
}
