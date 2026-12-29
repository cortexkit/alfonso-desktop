//! Programs that start a server in a container: Docker and Podman. What such
//! a command gives the server of the computer stands in its arguments, so a
//! server is called isolated only where [`Container::of`] has read all of them
//! and found nothing that opens the computer to it.
//!
//! The reading follows how both programs read their options: a long one takes
//! its value after `=` or from the next argument, short ones may stand
//! together, and the first argument that is no option is the image. What
//! comes after the image goes to the server and opens nothing.

/// The program that runs the containers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Docker,
    Podman,
}

/// What a command of one of them comes to for the computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// It runs a container that is given nothing of the computer.
    Apart,
    /// It runs a container, and one of its options opens something of the
    /// computer to it, or is one this app doesn't know.
    Opened,
    /// It doesn't run a container, such as `docker mcp gateway run`, which
    /// runs on the computer itself.
    NoContainer,
}

/// A program of either, with what its arguments come to. A limited sandbox
/// keeps every program from the service that runs the containers, so such a
/// program can only start without one, whatever it is asked to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Container {
    pub engine: Engine,
    pub reach: Reach,
}

impl Container {
    /// What `program` with `args` is, or none for any other program. It is
    /// known by the name of its file: with or without its path, and as Windows
    /// names it.
    pub fn of(program: &str, args: &[String]) -> Option<Self> {
        let file = program.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
        let engine = match file.strip_suffix(".exe").unwrap_or(&file) {
            "docker" => Engine::Docker,
            "podman" => Engine::Podman,
            _ => return None,
        };
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let reach = match args.as_slice() {
            ["run", options @ ..] | ["container", "run", options @ ..] => {
                if open_nothing(options) {
                    Reach::Apart
                } else {
                    Reach::Opened
                }
            }
            _ => Reach::NoContainer,
        };
        Some(Self { engine, reach })
    }

    pub fn apart(self) -> bool {
        self.reach == Reach::Apart
    }
}

/// Whether an option that opens nothing takes a value.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Takes {
    Nothing,
    /// Any value.
    Value,
    /// One of these values. Another one can open something.
    OneOf(&'static [&'static str]),
}

/// The options that open nothing of the computer, by both of their names.
/// Every other one counts as opening something: a folder, a device or a port,
/// and also an option newer than this app.
const HARMLESS: &[(Option<char>, &str, Takes)] = &[
    (Some('i'), "interactive", Takes::Nothing),
    (Some('t'), "tty", Takes::Nothing),
    (None, "rm", Takes::Nothing),
    (None, "init", Takes::Nothing),
    (None, "read-only", Takes::Nothing),
    (Some('e'), "env", Takes::Value),
    (None, "env-file", Takes::Value),
    (None, "name", Takes::Value),
    (Some('l'), "label", Takes::Value),
    (None, "pull", Takes::Value),
    (None, "platform", Takes::Value),
    (Some('m'), "memory", Takes::Value),
    (None, "cpus", Takes::Value),
    (None, "entrypoint", Takes::Value),
    (Some('u'), "user", Takes::Value),
    (Some('w'), "workdir", Takes::Value),
    (None, "cap-drop", Takes::Value),
    (None, "network", Takes::OneOf(&["none", "bridge"])),
    (
        None,
        "security-opt",
        Takes::OneOf(&[
            "no-new-privileges",
            "no-new-privileges=true",
            "no-new-privileges:true",
        ]),
    ),
];

/// Whether each option before the image opens nothing. A command that ends
/// before its image doesn't start, and nothing of it is opened so far.
fn open_nothing(args: &[&str]) -> bool {
    let mut args = args.iter().copied();
    while let Some(arg) = args.next() {
        let Some(option) = arg.strip_prefix('-') else {
            return true;
        };
        let harmless = match option.strip_prefix('-') {
            // Only the image follows.
            Some("") => return true,
            Some(long) => long_opens_nothing(long, &mut args),
            None => short_open_nothing(option, &mut args),
        };
        if !harmless {
            return false;
        }
    }
    true
}

/// `--name`, whose value follows `=` or is the next of `rest`.
fn long_opens_nothing<'a>(long: &str, rest: &mut impl Iterator<Item = &'a str>) -> bool {
    let (name, value) = match long.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (long, None),
    };
    let known = HARMLESS.iter().find(|(_, long, _)| *long == name);
    known.is_some_and(|(_, _, takes)| match (*takes, value) {
        (Takes::Nothing, value) => switch(value),
        (takes, Some(value)) => allows(takes, value),
        (takes, None) => next_allowed(takes, rest),
    })
}

/// `-it`: each letter is an option. The first that takes a value has the
/// letters after it as its value, or with none left the next of `rest`.
fn short_open_nothing<'a>(letters: &str, rest: &mut impl Iterator<Item = &'a str>) -> bool {
    let mut left = letters;
    while let Some(letter) = left.chars().next() {
        left = &left[letter.len_utf8()..];
        let known = HARMLESS.iter().find(|(short, _, _)| *short == Some(letter));
        let Some((_, _, takes)) = known else {
            return false;
        };
        let assigned = left.strip_prefix('=');
        match (*takes, assigned) {
            (Takes::Nothing, Some(value)) => return switch(Some(value)),
            (Takes::Nothing, None) => {}
            (takes, Some(value)) => return allows(takes, value),
            (takes, None) if left.is_empty() => return next_allowed(takes, rest),
            (takes, None) => return allows(takes, left),
        }
    }
    // A single `-` is no option of either program.
    !letters.is_empty()
}

/// The value of an option that is on by its name alone.
fn switch(value: Option<&str>) -> bool {
    matches!(value, None | Some("true" | "false"))
}

fn allows(takes: Takes, value: &str) -> bool {
    match takes {
        Takes::Nothing => false,
        Takes::Value => true,
        Takes::OneOf(values) => values.contains(&value),
    }
}

/// The value is the next argument. One that looks like an option isn't taken
/// for a value: should the program read it as an option after all, it could
/// open something unseen.
fn next_allowed<'a>(takes: Takes, rest: &mut impl Iterator<Item = &'a str>) -> bool {
    match rest.next() {
        None => true,
        Some(value) => !value.starts_with('-') && allows(takes, value),
    }
}

#[cfg(test)]
mod tests;
