//! Takes the notices file apart. The writer is `render` in `notices.py` of
//! CortexKit's `third-party-notices` action; the names here follow it.
//!
//! The file is a title and an opening sentence, whose words may change, then
//! the program's own license, which this page leaves out because it lists the
//! work of others. Four sections follow in a fixed order. Each says "None."
//! or holds:
//!
//! - **Rust libraries:** groups headed by a license, each a list of
//!   libraries and the one text they share; then libraries headed by the
//!   license they declare, each with all its license files by name; then
//!   further license files; then the notice files Apache-2.0 asks for.
//! - **Rust standard library:** its own files, which have no version and no
//!   address, then the crates it is built from.
//! - **Source code of parts under the Mozilla Public License:** a link each.
//! - **Other components:** fonts, icons, data files and other people's code
//!   inside a library.
//!
//! A text is printed once, in a block fenced with more backticks than it
//! holds in a row, under a numbered anchor. Everywhere else a link to the
//! anchor stands for it, also further up: the writer numbers the texts of
//! the last section before those of the standard library. So a text may
//! hold anything, headings and fences included, and nothing in it is read as
//! part of the file.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use super::{Part, Project, Unreadable};

type Read<T> = Result<T, Unreadable>;

const RUST: &str = "## Rust libraries";
const MOZILLA: &str = "## Source code of parts under the Mozilla Public License";
const COMPONENTS: &str = "## Other components";
/// The name the file's own heading gives the standard library, which this
/// page lists as one project.
const STANDARD_LIBRARY: &str = "Rust standard library";
const NONE: &str = "None.";
/// How the heading over the program's own license ends, after its name.
const OWN: &str = " itself";
/// Lines the writer adds under a project start with this.
const NOTE: &str = "  ";
/// What stands between a project and its license in the last sections.
const DASH: &str = " \u{2014} ";

pub(super) fn projects(file: &str) -> Read<Vec<Project>> {
    let mut reader = Reader {
        rest: file,
        line: 1,
        texts: BTreeMap::new(),
    };
    let mut found = Found::default();
    let mut own = false;
    loop {
        match reader.next("the section \u{201c}Rust libraries\u{201d}")? {
            RUST => break,
            line if !own && line.starts_with("## ") && line.ends_with(OWN) => {
                own_license(&mut reader)?;
                own = true;
            }
            line if line.starts_with("## ") => {
                return Err(reader.back("the section \u{201c}Rust libraries\u{201d} first"));
            }
            _ => {}
        }
    }
    reader.blank()?;
    rust(&mut reader, &mut found)?;
    reader.blank()?;
    let version = reader
        .next("the section \u{201c}Rust standard library\u{201d}")?
        .strip_prefix("## Rust standard library (Rust ")
        .and_then(|line| line.strip_suffix(')'))
        .and_then(plain)
        .ok_or_else(|| reader.back("the section \u{201c}Rust standard library\u{201d}"))?;
    reader.blank()?;
    standard_library(&mut reader, &mut found, &version)?;
    reader.blank()?;
    reader.exact(MOZILLA, "the section on the Mozilla Public License")?;
    reader.blank()?;
    let sources = mozilla(&mut reader)?;
    reader.blank()?;
    reader.exact(COMPONENTS, "the section \u{201c}Other components\u{201d}")?;
    reader.blank()?;
    components(&mut reader, &mut found)?;
    reader.blank()?;
    if !reader.rest.is_empty() {
        return Err(reader.here("the end of the file"));
    }
    found.finish(&reader, sources)
}

/// A sentence and the program's own license texts, one or more. The file
/// has none when the program has no open-source license.
fn own_license(reader: &mut Reader<'_>) -> Read<()> {
    reader.blank()?;
    reader.plain_line("what the program\u{2019}s own license is")?;
    reader.blank()?;
    reader.fenced()?;
    while reader.peek().is_some_and(|line| line.starts_with("```")) {
        reader.fenced()?;
    }
    Ok(())
}

/// "### license", its libraries and their text, over and over, then the
/// three other kinds of block, in the order the writer adds them.
fn rust(reader: &mut Reader<'_>, found: &mut Found) -> Read<()> {
    if reader.peek() == Some(NONE) {
        return reader.exact(NONE, NONE);
    }
    /// The kinds of block, in the order they come in.
    #[derive(PartialEq, PartialOrd)]
    enum Kind {
        Group,
        Declared,
        Further,
        Notices,
    }
    let mut last = Kind::Group;
    loop {
        let line = reader.next("a license heading")?;
        let heading = line
            .strip_prefix("### ")
            .and_then(plain)
            .ok_or_else(|| reader.back("a license heading"))?;
        let at = reader.line - 1;
        reader.blank()?;
        let kind = match line {
            "### Further license files in these packages" => {
                further(reader, found)?;
                Kind::Further
            }
            "### Apache notices" => {
                notices(reader, found)?;
                Kind::Notices
            }
            _ if group(reader, found, &heading)? => Kind::Group,
            _ => Kind::Declared,
        };
        // Libraries can share a text or declare a license any number of
        // times; the last two headings come once.
        if kind < last || (kind == last && kind >= Kind::Further) {
            return Err(Unreadable::Unexpected {
                line: at,
                expected: "the blocks of Rust libraries in their order",
            });
        }
        last = kind;
        if reader.peek() == Some("") {
            return Ok(());
        }
    }
}

/// The libraries under one license heading and what they share. True for
/// libraries that share one text, false for one library with its license
/// files by name.
fn group(reader: &mut Reader<'_>, found: &mut Found, license: &str) -> Read<bool> {
    let mut libraries = Vec::new();
    while reader.peek() != Some("") {
        let library = library(reader)?;
        libraries.push((library, group_notes(reader)?));
    }
    reader.blank()?;
    if reader.at_text() {
        if libraries.is_empty() {
            return Err(reader.here("a library before its license text"));
        }
        let text = reader.text()?;
        for (library, notes) in libraries {
            found.add(library, license, notes, text.clone());
        }
        return Ok(true);
    }
    let [(library, notes)] = libraries.as_slice() else {
        return Err(reader.here("a license text"));
    };
    if !notes.is_empty() {
        return Err(reader.here("a license text"));
    }
    loop {
        let name = reader.plain_line("the name of a license file")?;
        reader.blank()?;
        let text = reader.text()?;
        found.add(library.clone(), license, vec![name], text);
        if reader
            .peek()
            .is_none_or(|line| line.is_empty() || line.starts_with("### "))
        {
            return Ok(false);
        }
    }
}

/// "- [name](address) version".
fn library(reader: &mut Reader<'_>) -> Read<Listed> {
    let line = reader.next("a library")?;
    listed(line, |rest| rest.strip_prefix(' ').and_then(plain))
        .map(|(library, version)| Listed { version, ..library })
        .ok_or_else(|| reader.back("a library with its address and version"))
}

/// What the writer says of a library that doesn't bring its own text.
fn group_notes(reader: &mut Reader<'_>) -> Read<Vec<String>> {
    let mut notes = Vec::new();
    if let Some(line) = reader.peek()
        && line.starts_with("  This package has no such license file. The text comes from the [")
    {
        notes.push(reader.note("where the text comes from")?);
    }
    if reader.peek() == Some("  This package has no license file. The standard text is shown.") {
        notes.push(reader.note("a note")?);
        notes.push(reader.copyright_holders()?);
    }
    Ok(notes)
}

/// License files a package holds besides the ones its license names, such as
/// those of code inside it. They belong to the package and add no license to
/// its line.
fn further(reader: &mut Reader<'_>, found: &mut Found) -> Read<()> {
    file_blocks(reader, found, plain, |reader| reader.text())
}

/// The notice files Apache-2.0 asks to pass on. They have no anchor.
fn notices(reader: &mut Reader<'_>, found: &mut Found) -> Read<()> {
    file_blocks(
        reader,
        found,
        |name| matches!(name, "NOTICE" | "NOTICE.txt" | "NOTICE.md").then(|| name.to_owned()),
        |reader| {
            let text = reader.fenced()?;
            Ok(TextId::Inline(text))
        },
    )
}

/// "- [name](address) version: file" with the file's text, once or more.
fn file_blocks(
    reader: &mut Reader<'_>,
    found: &mut Found,
    file: impl Fn(&str) -> Option<String>,
    text: impl Fn(&mut Reader<'_>) -> Read<TextId>,
) -> Read<()> {
    loop {
        let line = reader.next("a library and its file")?;
        let (library, name) = listed(line, |rest| {
            let (version, name) = rest.strip_prefix(' ')?.split_once(": ")?;
            Some((plain(version)?, file(name)?))
        })
        .map(|(library, (version, name))| (Listed { version, ..library }, name))
        .ok_or_else(|| reader.back("a library, its version and its file"))?;
        reader.blank()?;
        let text = text(reader)?;
        found.add(library, "", vec![name], text);
        if !reader.peek().is_some_and(|line| line.starts_with("- ")) {
            return Ok(());
        }
    }
}

/// The standard library's own files, gathered into one project, then the
/// crates it is built from, each a project.
fn standard_library(reader: &mut Reader<'_>, found: &mut Found, rust: &str) -> Read<()> {
    reader.exact(
        "### In-tree files and directories",
        "the library's own files",
    )?;
    reader.blank()?;
    loop {
        let line = reader.next("a file of the standard library")?;
        let (path, license) = line
            .strip_prefix("- ")
            .and_then(|line| line.rsplit_once(DASH))
            .and_then(|(path, license)| Some((plain(path)?, plain(license)?)))
            .ok_or_else(|| reader.back("a file of the standard library and its license"))?;
        // "." is the whole library, which the project's own name says.
        let mut notes: Vec<String> = (path != ".").then_some(path).into_iter().collect();
        notes.extend(owners(reader)?.notes);
        let library = Listed {
            name: STANDARD_LIBRARY.to_owned(),
            version: rust.to_owned(),
            address: None,
        };
        texts(reader, found, &library, &license, &notes)?;
        if !reader.peek().is_some_and(|line| line.starts_with("- ")) {
            break;
        }
    }
    reader.exact(
        "### Out-of-tree crates",
        "the crates of the standard library",
    )?;
    reader.blank()?;
    loop {
        let (library, license) = licensed(reader)?;
        if library.version.is_empty() {
            return Err(reader.back("a crate with its version"));
        }
        let Owners { mut notes, named } = owners(reader)?;
        if reader.peek()
            == Some(
                "  The toolchain did not supply a package license file. The standard text is shown.",
            )
        {
            notes.push(reader.note("a note")?);
            if !named {
                notes.push(reader.copyright_holders()?);
            }
        }
        if let Some(line) = reader.peek()
            && let Some(rest) = line.strip_prefix("  [Source code for this version](")
        {
            // The section on the Mozilla license gives the same address, which
            // the project's page then shows.
            rest.strip_suffix(").")
                .filter(|url| is_address(url))
                .ok_or_else(|| reader.here("the address of the source code"))?;
            reader.next("a note")?;
        }
        texts(reader, found, &library, &license, &notes)?;
        if reader.peek() == Some("") {
            return Ok(());
        }
    }
}

struct Owners {
    notes: Vec<String>,
    /// Whether the file names an owner or an author at all.
    named: bool,
}

/// "Copyright: …" lines and "Authors: …".
fn owners(reader: &mut Reader<'_>) -> Read<Owners> {
    let mut owners = Owners {
        notes: Vec::new(),
        named: false,
    };
    while reader
        .peek()
        .is_some_and(|line| line.starts_with("  Copyright: "))
    {
        owners.named = true;
        // The toolchain can leave an owner blank, which says nothing.
        if reader.peek() == Some("  Copyright: ") {
            reader.next("who holds the copyright")?;
        } else {
            owners.notes.push(reader.note("who holds the copyright")?);
        }
    }
    if reader
        .peek()
        .is_some_and(|line| line.starts_with("  Authors: "))
    {
        owners.notes.push(reader.note("the authors")?);
        owners.named = true;
    }
    Ok(owners)
}

/// The blank line under a project's notes, then its texts.
fn texts(
    reader: &mut Reader<'_>,
    found: &mut Found,
    library: &Listed,
    license: &str,
    notes: &[String],
) -> Read<()> {
    reader.blank()?;
    loop {
        let text = reader.text()?;
        found.add(library.clone(), license, notes.to_vec(), text);
        if !reader.at_text() {
            return Ok(());
        }
    }
}

/// The exact source code address of each part under the Mozilla license, by
/// the part's name and version as one string, with its line.
fn mozilla(reader: &mut Reader<'_>) -> Read<Vec<(usize, String, String)>> {
    if reader.peek() == Some(NONE) {
        reader.exact(NONE, NONE)?;
        return Ok(Vec::new());
    }
    let mut sources = Vec::new();
    loop {
        let line = reader.next("a part and its source code")?;
        let (part, ()) = listed(line, |rest| rest.is_empty().then_some(()))
            .ok_or_else(|| reader.back("a part and its source code"))?;
        sources.extend(
            part.address
                .map(|address| (reader.line - 1, part.name, address)),
        );
        if reader.peek() == Some("") {
            return Ok(sources);
        }
    }
}

/// Parts that aren't Rust libraries of their own.
fn components(reader: &mut Reader<'_>, found: &mut Found) -> Read<()> {
    if reader.peek() == Some(NONE) {
        return reader.exact(NONE, NONE);
    }
    loop {
        let (component, license) = licensed(reader)?;
        let mut notes = Vec::new();
        if let Some(line) = reader.peek()
            && line.starts_with("  Part of ")
        {
            notes.push(reader.note("what it is part of")?);
        }
        if let Some(line) = reader.peek()
            && line.starts_with("  The source has no license file. It declares its license [here](")
        {
            if !line.ends_with("). The standard text is shown.") {
                return Err(reader.here("where the source declares its license"));
            }
            notes.push(reader.note("where the source declares its license")?);
            notes.push(reader.copyright_holders()?);
        }
        // Then any sentences of its own, which hold no link.
        while reader.peek().is_some_and(|line| line.starts_with(NOTE)) {
            let line = reader.next("a note")?;
            notes.push(plain(&line[NOTE.len()..]).ok_or_else(|| reader.back("a note"))?);
        }
        reader.blank()?;
        let text = reader.text()?;
        found.add(component, &license, notes, text);
        if reader.peek() == Some("") {
            return Ok(());
        }
    }
}

/// "- [name](address) version — license", where a component may have no
/// version.
fn licensed(reader: &mut Reader<'_>) -> Read<(Listed, String)> {
    let line = reader.next("a project")?;
    listed(line, |rest| {
        let (version, license) = rest.rsplit_once(DASH)?;
        let version = match version.strip_prefix(' ') {
            Some(version) => plain(version)?,
            None if version.is_empty() => String::new(),
            None => return None,
        };
        Some((version, plain(license)?))
    })
    .map(|(project, (version, license))| (Listed { version, ..project }, license))
    .ok_or_else(|| reader.back("a project with its address and license"))
}

/// A project as one line of the file names it.
#[derive(Clone)]
struct Listed {
    name: String,
    version: String,
    address: Option<String>,
}

/// "- [name](address)" and what `rest` makes of the remainder of the line.
fn listed<T>(line: &str, rest: impl FnOnce(&str) -> Option<T>) -> Option<(Listed, T)> {
    let (name, address, after) = link(line.strip_prefix("- ")?)?;
    let project = Listed {
        name,
        version: String::new(),
        address: Some(address.to_owned()),
    };
    Some((project, rest(after)?))
}

/// Where a text is, until the whole file is read: a link may stand above the
/// text it leads to.
#[derive(Clone)]
enum TextId {
    Numbered(usize),
    Inline(Arc<str>),
}

struct Reader<'a> {
    rest: &'a str,
    /// The line `rest` starts at, counted from one.
    line: usize,
    /// The numbered texts read so far, with the line of each link to one
    /// that hasn't been.
    texts: BTreeMap<usize, Arc<str>>,
}

impl<'a> Reader<'a> {
    fn here(&self, expected: &'static str) -> Unreadable {
        Unreadable::Unexpected {
            line: self.line,
            expected,
        }
    }

    /// The line just taken isn't what was expected.
    fn back(&self, expected: &'static str) -> Unreadable {
        Unreadable::Unexpected {
            line: self.line - 1,
            expected,
        }
    }

    /// The next line without its break. None at the end of the file, and for
    /// a last line without a break, which the writer never leaves.
    fn peek(&self) -> Option<&'a str> {
        self.rest.split_once('\n').map(|(line, _)| line)
    }

    fn next(&mut self, expected: &'static str) -> Read<&'a str> {
        let (line, rest) = self
            .rest
            .split_once('\n')
            .ok_or_else(|| self.here(expected))?;
        self.rest = rest;
        self.line += 1;
        Ok(line)
    }

    fn exact(&mut self, line: &str, expected: &'static str) -> Read<()> {
        if self.next(expected)? == line {
            Ok(())
        } else {
            Err(self.back(expected))
        }
    }

    fn blank(&mut self) -> Read<()> {
        self.exact("", "an empty line")
    }

    fn plain_line(&mut self, expected: &'static str) -> Read<String> {
        plain(self.next(expected)?).ok_or_else(|| self.back(expected))
    }

    /// One of the writer's own sentences under a project, with each link in
    /// it written out.
    fn note(&mut self, expected: &'static str) -> Read<String> {
        self.next(expected)?
            .strip_prefix(NOTE)
            .and_then(written_out)
            .ok_or_else(|| self.back(expected))
    }

    fn copyright_holders(&mut self) -> Read<String> {
        let expected = "who holds the copyright";
        match self.peek() {
            Some(line) if line.starts_with("  Copyright holders: ") && line.ends_with('.') => {
                self.note(expected)
            }
            _ => Err(self.here(expected)),
        }
    }

    /// Whether a license text or a link to one is next.
    fn at_text(&self) -> bool {
        self.peek()
            .is_some_and(|line| line.starts_with("<a id=") || line.starts_with("[License text]("))
    }

    /// A license text under its anchor, or the link to it, and the empty
    /// line after either.
    fn text(&mut self) -> Read<TextId> {
        let expected = "a license text";
        let line = self.next(expected)?;
        if let Some(number) = numbered(line, "[License text](#license-text-", ")") {
            self.blank()?;
            return Ok(TextId::Numbered(number));
        }
        let number = numbered(line, "<a id=\"license-text-", "\"></a>")
            .filter(|number| !self.texts.contains_key(number))
            .ok_or_else(|| self.back(expected))?;
        self.blank()?;
        let text = self.fenced()?;
        self.texts.insert(number, text);
        Ok(TextId::Numbered(number))
    }

    /// A fenced block and the empty line after it. The fence is one backtick
    /// longer than any run of them in the text, so where the fence first
    /// comes again the text ends.
    fn fenced(&mut self) -> Read<Arc<str>> {
        let expected = "a license text in a fenced block";
        let fence = self.next(expected)?;
        if fence.len() < 3 || fence.bytes().any(|byte| byte != b'`') {
            return Err(self.back(expected));
        }
        let end = self
            .rest
            .find(fence)
            .ok_or_else(|| self.here("the end of this license text"))?;
        let block = &self.rest[..end];
        let line = self.line + block.matches('\n').count();
        let after = self.rest[end + fence.len()..].strip_prefix("\n\n");
        let (Some(text), Some(after)) = (block.strip_suffix('\n'), after) else {
            return Err(Unreadable::Unexpected {
                line,
                expected: "the end of this license text",
            });
        };
        let longest = block
            .split(|c| c != '`')
            .map(str::len)
            .max()
            .unwrap_or_default();
        if fence.len() != 3.max(longest + 1) {
            return Err(self.back("a fence one longer than the text needs"));
        }
        self.rest = after;
        self.line = line + 2;
        Ok(text.into())
    }
}

/// The number in `line` between `before` and `after`, written as the writer
/// writes it.
fn numbered(line: &str, before: &str, after: &str) -> Option<usize> {
    let digits = line.strip_prefix(before)?.strip_suffix(after)?;
    let number = digits.parse().ok()?;
    (number > 0 && usize::to_string(&number) == digits).then_some(number)
}

/// The characters the writer puts a backslash before.
const ESCAPED: &str = "\\`*_{}[]<>|";

/// One piece of text the writer made safe for Markdown, as it was: with
/// single spaces, and each character with a meaning behind a backslash. None
/// when it isn't that, or is empty.
fn plain(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push(chars.next().filter(|c| ESCAPED.contains(*c))?),
            c if ESCAPED.contains(c) => return None,
            ' ' if out.is_empty() || out.ends_with(' ') => return None,
            c if c != ' ' && c.is_whitespace() => return None,
            c => out.push(c),
        }
    }
    (!out.is_empty() && !out.ends_with(' ')).then_some(out)
}

/// A sentence of the writer's with each link as its words and, in brackets,
/// its address, so nothing the sentence says is lost.
fn written_out(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = opening_bracket(rest) {
        let (label, address, after) = link(&rest[at..])?;
        let before = &rest[..at];
        // The words before a link end in a space, which `plain` alone
        // doesn't take.
        out.push_str(&plain(before.strip_suffix(' ')?)?);
        out.push_str(&format!(" {label} ({address})"));
        rest = after;
        if rest.is_empty() {
            return Some(out);
        }
        // What follows a link in these sentences: "." or ", commit …" or
        // ". The standard text is shown."
        let mark = rest.chars().next().filter(|c| matches!(c, '.' | ','))?;
        out.push(mark);
        rest = &rest[1..];
        if rest.is_empty() {
            return Some(out);
        }
        out.push(' ');
        rest = rest.strip_prefix(' ')?;
    }
    out.push_str(&plain(rest)?);
    Some(out)
}

/// Where the first bracket stands that isn't behind a backslash.
fn opening_bracket(text: &str) -> Option<usize> {
    unescaped(text, '[')
}

fn unescaped(text: &str, wanted: char) -> Option<usize> {
    let mut escaped = false;
    text.char_indices().find_map(|(at, c)| {
        let found = !escaped && c == wanted;
        escaped = !escaped && c == '\\';
        found.then_some(at)
    })
}

/// "[words](address)" at the start of `text`: the words, the address and
/// what follows.
fn link(text: &str) -> Option<(String, &str, &str)> {
    let inner = text.strip_prefix('[')?;
    let end = unescaped(inner, ']')?;
    let label = plain(&inner[..end])?;
    let (address, after) = inner[end + 1..].strip_prefix('(')?.split_once(')')?;
    is_address(address).then_some((label, address, after))
}

/// Whether `url` is a web address as the writer leaves it: http or https,
/// with a host and no account, and every other character percent-encoded.
/// Pressing a project's address opens it in the browser, so nothing else may
/// come through.
fn is_address(url: &str) -> bool {
    let safe = |byte: u8| byte.is_ascii_alphanumeric() || b"_.-~:/?#@!$&'+,;=%".contains(&byte);
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        && !host.is_empty()
        && !host.contains('@')
        && url.bytes().all(safe)
}

/// The projects read so far, each once by name and version.
#[derive(Default)]
struct Found {
    projects: Vec<Gathered>,
    by_name: HashMap<(String, String), usize>,
}

struct Gathered {
    name: String,
    version: String,
    address: Option<String>,
    /// The exact source code of a part under the Mozilla license.
    source: Option<String>,
    licenses: Vec<String>,
    /// Each text the file gives the project, with the notes beside it.
    texts: Vec<(Vec<String>, TextId)>,
}

impl Found {
    /// Adds a text to the project `listed` names. An empty `license` is for
    /// a file that says nothing about the project's own license.
    fn add(&mut self, listed: Listed, license: &str, notes: Vec<String>, text: TextId) {
        let key = (listed.name.clone(), listed.version.clone());
        let at = *self.by_name.entry(key).or_insert_with(|| {
            self.projects.push(Gathered {
                name: listed.name,
                version: listed.version,
                address: None,
                source: None,
                licenses: Vec::new(),
                texts: Vec::new(),
            });
            self.projects.len() - 1
        });
        let project = &mut self.projects[at];
        // The first address given: a library's own page, before the one the
        // standard library's list gives for the same version.
        if project.address.is_none() {
            project.address = listed.address;
        }
        add_license(&mut project.licenses, license);
        project.texts.push((notes, text));
    }

    /// The projects with their texts in place of links to them, and the
    /// exact source code address for each part under the Mozilla license.
    fn finish(
        mut self,
        reader: &Reader<'_>,
        sources: Vec<(usize, String, String)>,
    ) -> Read<Vec<Project>> {
        // The writer numbers texts from one without a gap.
        if reader.texts.keys().copied().ne(1..=reader.texts.len()) {
            return Err(reader.here("no number missing among the license texts"));
        }
        let mut parts_named: HashMap<String, Vec<usize>> = HashMap::new();
        for (at, project) in self.projects.iter().enumerate() {
            let named = format!("{} {}", project.name, project.version);
            parts_named
                .entry(named.trim_end().to_owned())
                .or_default()
                .push(at);
        }
        for (line, part, address) in sources {
            let Some(named) = parts_named.get(&part) else {
                return Err(Unreadable::Unexpected {
                    line,
                    expected: "a part that the file also lists with its license",
                });
            };
            for at in named {
                self.projects[*at].source = Some(address.clone());
            }
        }
        self.projects
            .into_iter()
            .map(|project| {
                let mut addresses: Vec<_> = project.address.into_iter().collect();
                addresses.extend(project.source.filter(|source| !addresses.contains(source)));
                Ok(Project {
                    parts: parts(reader, project.texts)?,
                    licenses: project.licenses,
                    name: project.name,
                    version: project.version,
                    addresses,
                })
            })
            .collect()
    }
}

/// Each different text once, under everything the file says beside it. A
/// license file with nothing in it is no text to show.
fn parts(reader: &Reader<'_>, texts: Vec<(Vec<String>, TextId)>) -> Read<Vec<Part>> {
    let mut parts: Vec<(Vec<Vec<String>>, Arc<str>)> = Vec::new();
    for (notes, text) in texts {
        let text = match text {
            TextId::Inline(text) => text,
            TextId::Numbered(number) => reader
                .texts
                .get(&number)
                .cloned()
                .ok_or_else(|| reader.here("the license text every link leads to"))?,
        };
        if text.trim().is_empty() {
            continue;
        }
        match parts.iter_mut().find(|(_, held)| *held == text) {
            Some((held, _)) if held.contains(&notes) => {}
            Some((held, _)) => held.push(notes),
            None => parts.push((vec![notes], text)),
        }
    }
    Ok(parts
        .into_iter()
        .map(|(notes, text)| Part {
            notes: notes.concat(),
            text,
        })
        .collect())
}

/// Adds what `license` says to the ones a project is under. The file can
/// name a project's license twice: once as the one used, "MIT", and once as
/// the project declares it, "MIT OR Apache-2.0". Whichever says all the other
/// does is kept.
pub(super) fn add_license(held: &mut Vec<String>, license: &str) {
    let new: Vec<_> = names(license).collect();
    let covers = |all: &[&str], some: &[&str]| some.iter().all(|name| all.contains(name));
    let known: Vec<_> = held.iter().flat_map(|held| names(held)).collect();
    if covers(&known, &new) {
        return;
    }
    if covers(&new, &known) {
        *held = all_of(license).map(str::to_owned).collect();
        return;
    }
    let more: Vec<_> = all_of(license)
        .filter(|one| !covers(&known, &names(one).collect::<Vec<_>>()))
        .map(str::to_owned)
        .collect();
    held.extend(more);
}

/// The parts of a license expression that all apply: those between its
/// "AND"s, each without the brackets around it. An expression that is a
/// choice as a whole is one part.
fn all_of(expression: &str) -> impl Iterator<Item = &str> {
    let mut depth = 0_i32;
    let mut ands = Vec::new();
    let mut choice = false;
    for (at, c) in expression.char_indices() {
        let rest = &expression[at..];
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '/' if depth == 0 => choice = true,
            ' ' if depth == 0 && rest.starts_with(" OR ") => choice = true,
            ' ' if depth == 0 && rest.starts_with(AND) => ands.push(at),
            _ => {}
        }
    }
    if choice {
        ands.clear();
    }
    let mut from = 0;
    let mut parts = Vec::new();
    for at in ands {
        parts.push(&expression[from..at]);
        from = at + AND.len();
    }
    parts.push(&expression[from..]);
    parts.into_iter().map(move |part| {
        part.strip_prefix('(')
            .and_then(|part| part.strip_suffix(')'))
            .filter(|_| !choice)
            .unwrap_or(part)
    })
}

const AND: &str = " AND ";

/// The licenses a license expression names.
fn names(expression: &str) -> impl Iterator<Item = &str> {
    expression
        .split(['(', ')', '/'])
        .flat_map(|part| part.split(" OR "))
        .flat_map(|part| part.split(AND))
        .map(str::trim)
        .filter(|name| !name.is_empty())
}
