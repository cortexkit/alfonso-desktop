//! A command line, as a server's instructions print one to be typed in a
//! terminal. It is split into words the way this computer's shell does it
//! ([`Shell`]), and nothing else of a shell is followed: no variable is
//! filled in and nothing runs. Leading `NAME=value` words are the program's
//! environment variables, each value a [`Secret`]; the next word is the
//! program and the rest are its arguments.
//!
//! The server is named after the package that a package runner such as `npx`
//! is given, or else after the program.
//!
//! A word alone that looks like a key is no command: it would be shown as the
//! program's name.

use zeroize::{Zeroize as _, Zeroizing};

use super::{Entry, Program, Read, Row, Secret, Variable, absolute, variable_name_ok};

/// The longest command line read, in bytes: about the longest Windows takes.
const MAX_BYTES: usize = 32 * 1024;

/// From how many bytes on a word alone with a digit in it is taken for a key.
const KEY_BYTES: usize = 20;

/// Whose rules split a command line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    /// Quotes and backslashes.
    Unix,
    /// Quotes alone: a backslash is a part of a path.
    Windows,
}

impl Shell {
    /// This computer's.
    pub fn here() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else {
            Self::Unix
        }
    }
}

/// Why a text is no command line.
#[derive(Debug, PartialEq, Eq)]
enum Fault {
    OpenQuote,
    /// It goes on after the end of its line.
    Lines,
}

/// Reads one command line.
pub(super) fn read(text: &str, shell: Shell) -> Read {
    if text.len() > MAX_BYTES || text.contains('\0') {
        return Read::Unreadable;
    }
    let mut words = match split(text, shell) {
        Ok(words) => words,
        Err(Fault::OpenQuote) => return Read::OpenQuote,
        Err(Fault::Lines) => return Read::Unreadable,
    };
    // `env NAME=value program` says the same as the words after `env`.
    let start = usize::from(
        words.first().is_some_and(|word| word == "env")
            && words.get(1).is_some_and(|word| assigned(word).is_some()),
    );
    let program = words[start..]
        .iter()
        .position(|word| assigned(word).is_none())
        .map(|at| start + at);
    let Some(program) = program.filter(|at| !words[*at].is_empty()) else {
        return Read::Unreadable;
    };
    if (words.len() == 1 && may_be_key(&words[0])) || names_header(&words[program]) {
        return Read::Unreadable;
    }
    let mut env: Vec<Variable> = Vec::new();
    for word in &words[start..program] {
        if let Some((name, value)) = assigned(word) {
            // The last of two with the same name counts, as in a shell.
            env.retain(|variable| variable.name != name);
            env.push(Variable {
                name: name.to_owned(),
                value: Secret(Zeroizing::new(value.to_owned())),
            });
        }
    }
    let args = Zeroizing::new(words.split_off(program + 1));
    let command = std::mem::take(&mut words[program]);
    Read::Rows(vec![Row {
        name: name(&command, &args),
        entry: Entry::Local,
        program: Some(Program {
            command,
            args,
            cwd: None,
            env,
        }),
    }])
}

/// `text` as words. The words erase themselves, since one may hold a key.
fn split(text: &str, shell: Shell) -> Result<Zeroizing<Vec<String>>, Fault> {
    let backslash = shell == Shell::Unix;
    let mut words = Zeroizing::new(Vec::new());
    // Room for the longest word there can be, so that growing never leaves a
    // copy of one behind.
    let mut word = Zeroizing::new(String::with_capacity(text.len()));
    let mut started = false;
    let mut quote = None;
    let mut chars = text.chars().filter(|ch| *ch != '\r').peekable();
    while let Some(ch) = chars.next() {
        match (quote, ch) {
            (Some(open), _) if ch == open => quote = None,
            (Some('"'), '\\') if backslash => match chars.peek() {
                Some('\n') => {
                    chars.next();
                }
                Some(&next @ ('"' | '\\' | '$' | '`')) => {
                    chars.next();
                    word.push(next);
                }
                _ => word.push('\\'),
            },
            (Some(_), _) => word.push(ch),
            (None, '\'' | '"') => {
                quote = Some(ch);
                started = true;
            }
            (None, '\\') if backslash => match chars.next() {
                // The command goes on in the next line.
                Some('\n') => {}
                next => {
                    word.push(next.unwrap_or('\\'));
                    started = true;
                }
            },
            (None, '\n') => return Err(Fault::Lines),
            (None, _) if ch.is_whitespace() => {
                if std::mem::take(&mut started) {
                    words.push(word.as_str().to_owned());
                    word.zeroize();
                }
            }
            (None, _) => {
                word.push(ch);
                started = true;
            }
        }
    }
    if quote.is_some() {
        return Err(Fault::OpenQuote);
    }
    if started {
        words.push(word.as_str().to_owned());
    }
    Ok(words)
}

/// The name and the value of a word that sets a variable, as a shell reads
/// one before a command.
fn assigned(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let starts = name
        .chars()
        .next()
        .is_some_and(|ch| ch == '_' || ch.is_ascii_alphabetic());
    let plain = name
        .chars()
        .all(|ch| ch == '_' || ch.is_ascii_alphanumeric());
    (starts && plain && variable_name_ok(name)).then_some((name, value))
}

/// Whether a word that stands alone looks like a key: long, with a digit in
/// it, and no path.
fn may_be_key(word: &str) -> bool {
    word.len() >= KEY_BYTES && word.contains(|ch: char| ch.is_ascii_digit()) && !absolute(word)
}

/// Whether the text starts as a copied header does, whose value is a key.
fn names_header(word: &str) -> bool {
    word.ends_with(':') || word.eq_ignore_ascii_case("bearer")
}

/// The programs that run a package they are given, with the word that has to
/// come first for it, where one has to.
const RUNNERS: [(&str, &[&str]); 8] = [
    ("npx", &[]),
    ("bunx", &[]),
    ("uvx", &[]),
    ("pipx", &["run"]),
    ("pnpm", &["dlx"]),
    ("yarn", &["dlx"]),
    ("npm", &["exec", "x"]),
    ("bun", &["x"]),
];

/// What the server is called: its package, or else its program.
fn name(program: &str, args: &[String]) -> String {
    let own = file_name(program);
    package(own, args)
        .map(package_name)
        .filter(|name| !name.is_empty())
        .unwrap_or(own)
        .to_owned()
}

/// A program's own name, without its folder and without what Windows ends a
/// program's file name with.
fn file_name(program: &str) -> &str {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    match name.rsplit_once('.') {
        Some((stem, end))
            if ["exe", "cmd", "bat", "ps1"]
                .iter()
                .any(|one| end.eq_ignore_ascii_case(one)) =>
        {
            stem
        }
        _ => name,
    }
}

/// The package a package runner is given, or none for any other program.
fn package<'a>(runner: &str, args: &'a [String]) -> Option<&'a str> {
    let (_, first) = RUNNERS.iter().find(|(name, _)| *name == runner)?;
    let mut args = args.iter().map(String::as_str);
    if !first.is_empty() && !first.contains(&args.next()?) {
        return None;
    }
    while let Some(arg) = args.next() {
        let (flag, given) = match arg.split_once('=') {
            Some((flag, given)) if arg.starts_with('-') => (flag, Some(given)),
            _ => (arg, None),
        };
        match flag {
            "-p" | "--package" | "--from" | "--spec" => return given.or_else(|| args.next()),
            // Each takes a value that isn't the package.
            "--with" | "--python" if given.is_none() => {
                args.next();
            }
            _ if arg.starts_with('-') => {}
            _ => return Some(arg),
        }
    }
    None
}

/// A package's name without its scope or address and without its version.
fn package_name(package: &str) -> &str {
    let name = package.rsplit('/').next().unwrap_or(package);
    let name = name.split(['@', '=', '<', '>', '~', '[']).next();
    let name = name.unwrap_or_default();
    name.strip_suffix(".git").unwrap_or(name)
}

#[cfg(test)]
mod tests;
