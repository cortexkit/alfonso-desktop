//! What the page Install MCP server fills itself in from: text the person
//! pasted, or a file they opened. It may be an `mcp.json`, a Codex
//! configuration ([`codex`]), a command line ([`command`]) or a server's
//! address. Whichever it is comes to the servers it names, one row each, in
//! the order the text lists them. A single server fills the form at once;
//! several are listed for the person to pick one ([`Import`]). Reading never
//! runs or connects anything.
//!
//! An `mcp.json` and a Codex configuration are read by the same rules.
//! The text is read member by member as it is parsed, never through a map,
//! which would keep one of two members of the same name. Its top level must
//! be an object with exactly one `mcpServers` member whose value is an
//! object; any other text is unreadable. Other top-level members are skipped
//! unread. Each member of `mcpServers` is one row, even when two share a
//! name, and each row takes its fields from its own member alone.
//!
//! A row is a server at an address ([`Entry::Http`]) only when it holds
//! exactly what this app can add: a `url` that may be added, perhaps a
//! `type` of `http` or `streamable-http`, and perhaps a `headers` object
//! holding exactly one header whose name is an HTTP token and whose value is
//! a key ([`header_value_ok`]). A row with a `command` and no `url` runs a
//! program on this computer ([`Entry::Local`]). Anything else is
//! [`Entry::Unsupported`]: nothing is cut off or left out to make a row fit.
//!
//! A local row also has its [`Program`] when the stdio form can take it: a
//! `command` that is text and not empty, and otherwise only `args` that are
//! all text, an `env` object of text values under names a variable may have,
//! an absolute `cwd`, and a `type` of `stdio`. Members that would choose the
//! program's sandbox are passed over, since that choice is made in the app.
//! Any other member leaves the row listed without a program.
//!
//! The value of a header or an environment variable may be a key. It is kept
//! only as a [`Secret`], which erases itself, prints as hidden and is never
//! shown: the previews ([`preview`], [`preview_programs`]) draw a mask in its
//! place. The text read is erased once it is parsed, and also when it can't
//! be read.

use std::collections::HashSet;
use std::fmt::{self, Write as _};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::de::{
    Deserialize, DeserializeSeed, Deserializer, Error as _, IgnoredAny, MapAccess, SeqAccess,
    Visitor,
};
use serde_json::Value;
use serde_json::value::RawValue;
use zeroize::Zeroizing;

use super::stdio::entry::absolute;
use super::{URL_RULE, imported_name, typed_name};
use crate::wire::connections::add_mcp::{address_ok, header_name_ok, name_ok};
use crate::wire::disguises_text;

mod codex;
mod command;

pub use command::Shell;

/// The most text one import reads, pasted or from a file: 1 MiB.
pub const MAX_BYTES: usize = 1024 * 1024;

/// What a preview shows in place of a header's or a variable's value: the
/// same eight dots whatever the value, so not even its length shows.
pub const MASK: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";

/// The `type` values an added server may name: both mean the one way this
/// app adds a server at an address.
const HTTP_TYPES: [&str; 2] = ["http", "streamable-http"];

/// The one `type` a program's row may name.
const STDIO_TYPE: &str = "stdio";

/// What the page says of text or a file it can't fill the form from.
pub const UNREADABLE: &str = "This isn\u{2019}t an mcp.json, a command or a URL this app can read.";
pub const TOO_LARGE: &str = "This is larger than 1 MB, the most a configuration may be.";
pub const OPEN_QUOTE: &str = "This command has a quote that isn\u{2019}t closed.";
pub const NO_SERVERS: &str = "This configuration lists no servers.";
/// What it says of a server it can't install as the configuration has it.
pub const UNSUPPORTED: &str = "This entry can\u{2019}t be installed here.";

/// The value of an imported header or environment variable, which may be a
/// key. It erases itself when dropped, prints as hidden, and can't be copied
/// or compared. It leaves only into the protected key field
/// ([`Secret::into_text`]).
pub struct Secret(Zeroizing<String>);

impl Secret {
    /// The key's text, for the protected key field to take. It erases itself
    /// when dropped.
    pub fn into_text(self) -> Zeroizing<String> {
        self.0
    }

    #[cfg(test)]
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([hidden])")
    }
}

/// Whether `value` may be a header's key: not blank, and with no control
/// character, which a header can't carry.
pub fn header_value_ok(value: &str) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control)
}

/// The one header an imported server is reached with.
#[derive(Debug)]
pub struct Header {
    /// The header's name as written, letter case kept.
    pub name: String,
    pub value: Secret,
}

/// The `type` an imported server names, when it names one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Http,
    StreamableHttp,
}

impl Transport {
    /// The word as the file writes it.
    pub fn word(self) -> &'static str {
        match self {
            Transport::Http => HTTP_TYPES[0],
            Transport::StreamableHttp => HTTP_TYPES[1],
        }
    }
}

/// A server at an address, as one row of the import names it.
#[derive(Debug)]
pub struct Http {
    /// The exact address, byte for byte as written.
    pub url: String,
    pub transport: Option<Transport>,
    pub header: Option<Header>,
}

/// One environment variable of an imported program. Every one is secret,
/// whatever its name: a file doesn't say which values are keys, and only the
/// person may mark one as not secret.
#[derive(Debug)]
pub struct Variable {
    /// The variable's name as written.
    pub name: String,
    pub value: Secret,
}

/// Whether `name` may name an environment variable: not empty, and with
/// neither `=` nor NUL, which end a name where a program's variables are
/// passed to it.
pub(super) fn variable_name_ok(name: &str) -> bool {
    !name.is_empty() && !name.contains(['=', '\0'])
}

/// A program to run on this computer, as one row of the import names it.
/// Each text is exactly as written, and a command line in `command` stays
/// one text: the form's own rules say whether it may be used. It prints only
/// how much it holds, since a path or an argument can be private too.
pub struct Program {
    pub command: String,
    /// Erased when dropped, since an argument can hold a key.
    pub args: Zeroizing<Vec<String>>,
    /// The folder it starts in, an absolute path.
    pub cwd: Option<String>,
    /// Its variables, in the file's order, no two of the same name.
    pub env: Vec<Variable>,
}

impl fmt::Debug for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Program")
            .field("args", &self.args.len())
            .field("env", &self.env.len())
            .finish_non_exhaustive()
    }
}

/// What one row of the import is.
#[derive(Debug)]
pub enum Entry {
    /// A server this app can add.
    Http(Http),
    /// A program to run on this computer. The row's [`Row::program`] says
    /// whether the stdio form can take it.
    Local,
    /// Anything else. The row is listed and can't be reviewed.
    Unsupported,
}

/// One member of `mcpServers`.
#[derive(Debug)]
pub struct Row {
    /// The member's name as written, which may not be a name a server can
    /// take ([`Row::label`]).
    pub name: String,
    pub entry: Entry,
    /// The program of an [`Entry::Local`] row the stdio form can take. None
    /// for any other row.
    pub program: Option<Program>,
}

/// What a row is called where it is listed: its name when a server may take
/// it, otherwise its place in the list, counted from 1, since a name that
/// fails the rules may hold characters that disguise text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label<'a> {
    Name(&'a str),
    Position(usize),
}

impl Label<'_> {
    /// The label as a row or the preview writes it.
    pub fn words(self) -> String {
        match self {
            Label::Name(name) => name.to_owned(),
            Label::Position(position) => format!("Entry {position}"),
        }
    }
}

impl Row {
    /// What the row is called where it is listed, given its index.
    pub fn label(&self, index: usize) -> Label<'_> {
        if name_ok(&self.name) {
            Label::Name(&self.name)
        } else {
            Label::Position(index + 1)
        }
    }

    /// Whether the row is a server the HTTP form can take.
    pub fn reviewable(&self) -> bool {
        matches!(self.entry, Entry::Http(_))
    }

    /// Whether the row can fill either form.
    pub fn takes(&self) -> bool {
        self.reviewable() || self.program.is_some()
    }
}

/// What one import came to.
#[derive(Debug)]
pub enum Read {
    /// More than [`MAX_BYTES`].
    TooLarge,
    /// Not text, or none of what can be read here.
    Unreadable,
    /// A command line whose last quote isn't closed.
    OpenQuote,
    /// An address no server may be added at.
    Address,
    /// The servers named, in order; perhaps none.
    Rows(Vec<Row>),
}

impl Read {
    /// Why nothing can be filled in from it. None when there is a server to
    /// take or to pick.
    pub fn said(&self) -> Option<&'static str> {
        match self {
            Self::TooLarge => Some(TOO_LARGE),
            Self::Unreadable => Some(UNREADABLE),
            Self::OpenQuote => Some(OPEN_QUOTE),
            Self::Address => Some(URL_RULE),
            Self::Rows(rows) => match rows.as_slice() {
                [] => Some(NO_SERVERS),
                [row] if !row.takes() => Some(UNSUPPORTED),
                _ => None,
            },
        }
    }
}

/// Reads pasted text, then erases it.
pub fn read(text: Zeroizing<String>) -> Read {
    read_as(&text, Shell::here())
}

/// Reads a file's bytes, which must be UTF-8 text, then erases them.
pub fn read_bytes(bytes: Zeroizing<Vec<u8>>) -> Read {
    if bytes.len() > MAX_BYTES {
        return Read::TooLarge;
    }
    match std::str::from_utf8(&bytes) {
        Ok(text) => read_as(text, Shell::here()),
        Err(_) => Read::Unreadable,
    }
}

/// Reads `text` by what it is, a command line as `shell` splits one.
fn read_as(text: &str, shell: Shell) -> Read {
    if text.len() > MAX_BYTES {
        return Read::TooLarge;
    }
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.starts_with('{') {
        json(text)
    } else if codex::names_servers(text) {
        codex::read(text)
    } else if text.is_empty() || text.starts_with('[') {
        Read::Unreadable
    } else if is_address(text) {
        address(text)
    } else {
        command::read(text, shell)
    }
}

/// Whether `text` is one word that starts as a web address does.
fn is_address(text: &str) -> bool {
    let starts = |scheme: &str| {
        text.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    };
    (starts("https://") || starts("http://")) && !text.contains(char::is_whitespace)
}

/// The server at the pasted address, named after its host.
fn address(url: &str) -> Read {
    if !address_ok(url) {
        return Read::Address;
    }
    Read::Rows(vec![Row {
        name: typed_name(url),
        entry: Entry::Http(Http {
            url: url.to_owned(),
            transport: None,
            header: None,
        }),
        program: None,
    }])
}

fn json(text: &str) -> Read {
    let mut reader = serde_json::Deserializer::from_str(text);
    let rows = Top
        .deserialize(&mut reader)
        .and_then(|rows| reader.end().map(|()| rows));
    match rows {
        Ok(rows) => Read::Rows(rows),
        Err(_) => Read::Unreadable,
    }
}

/// A preview of the servers at an address among `rows`, in order. Each shows its name (escaped as JSON, or its place when a server
/// can't take it), its address, any `type`, and its header's name with
/// [`MASK`] for the value. Nothing else of the text is ever drawn. No lines
/// when no row can be reviewed.
pub fn preview(rows: &[Row]) -> Vec<String> {
    let shown = rows.iter().enumerate().filter_map(|(index, row)| {
        let Entry::Http(http) = &row.entry else {
            return None;
        };
        let mut members = vec![vec![format!("\"url\": {}", quoted(&http.url))]];
        if let Some(transport) = http.transport {
            members.push(vec![format!("\"type\": {}", quoted(transport.word()))]);
        }
        if let Some(header) = &http.header {
            members.push(masked("headers", [header.name.as_str()]));
        }
        Some((row.label(index), members))
    });
    code_block(shown.collect())
}

/// A preview of the programs among `rows`, in order. Each shows its name as [`preview`] does and what it fills the form
/// with: its command, its arguments, its working folder, and its variables'
/// names with [`MASK`] for each value. Nothing else of the text is ever
/// drawn. No lines when no row has a program.
pub fn preview_programs(rows: &[Row]) -> Vec<String> {
    let shown = rows.iter().enumerate().filter_map(|(index, row)| {
        let program = row.program.as_ref()?;
        let mut members = vec![vec![format!("\"command\": {}", quoted(&program.command))]];
        if !program.args.is_empty() {
            let args: Vec<String> = program.args.iter().map(|arg| quoted(arg)).collect();
            members.push(vec![format!("\"args\": [{}]", args.join(", "))]);
        }
        if let Some(cwd) = &program.cwd {
            members.push(vec![format!("\"cwd\": {}", quoted(cwd))]);
        }
        if !program.env.is_empty() {
            let names = program.env.iter().map(|variable| variable.name.as_str());
            members.push(masked("env", names));
        }
        Some((row.label(index), members))
    });
    code_block(shown.collect())
}

/// A preview's lines: an `mcp.json` holding `shown`, each row by its label
/// with its members, one or more lines each.
fn code_block(shown: Vec<(Label<'_>, Vec<Vec<String>>)>) -> Vec<String> {
    if shown.is_empty() {
        return Vec::new();
    }
    let mut lines = vec!["{".to_owned(), "  \"mcpServers\": {".to_owned()];
    let last = shown.len() - 1;
    for (at, (label, members)) in shown.into_iter().enumerate() {
        let key = match label {
            Label::Name(name) => quoted(name),
            // A placeholder in no quotes, so it can't be read as a name.
            position @ Label::Position(_) => position.words(),
        };
        lines.push(format!("    {key}: {{"));
        lines.extend(
            listed(members)
                .into_iter()
                .map(|line| format!("      {line}")),
        );
        lines.push(if at < last {
            "    },".into()
        } else {
            "    }".into()
        });
    }
    lines.push("  }".to_owned());
    lines.push("}".to_owned());
    lines
}

/// The object `member` with one member for each of `names`, every value
/// [`MASK`].
fn masked<'a>(member: &str, names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let members = names
        .into_iter()
        .map(|name| vec![format!("{}: {}", quoted(name), quoted(MASK))])
        .collect();
    let mut lines = vec![format!("\"{member}\": {{")];
    lines.extend(listed(members).into_iter().map(|line| format!("  {line}")));
    lines.push("}".to_owned());
    lines
}

/// An object's members one after another, a comma after each but the last.
fn listed(members: Vec<Vec<String>>) -> Vec<String> {
    let last = members.len().saturating_sub(1);
    let mut lines = Vec::new();
    for (at, member) in members.into_iter().enumerate() {
        lines.extend(member);
        if at < last
            && let Some(line) = lines.last_mut()
        {
            line.push(',');
        }
    }
    lines
}

/// `text` as a JSON string, quotes and escapes included. A character that
/// would change the lines or the order the text reads in shows as its
/// escape, so a program never looks like another one.
fn quoted(text: &str) -> String {
    let json = serde_json::to_string(text).expect("a string always encodes");
    let mut shown = String::with_capacity(json.len());
    for ch in json.chars() {
        if disguises_text(ch) {
            // Each of them is one UTF-16 unit, so one escape writes it.
            let _ = write!(shown, "\\u{:04x}", u32::from(ch));
        } else {
            shown.push(ch);
        }
    }
    shown
}

/// A server at an address, with the name it fills in.
#[derive(Debug)]
pub struct Reviewed {
    /// The row's name when a server may take it, otherwise empty: Continue
    /// then waits for the person to name the server.
    pub name: String,
    pub url: String,
    pub header: Option<Header>,
}

/// A program, with the name it fills in. The form then judges each field by
/// its own rules.
#[derive(Debug)]
pub struct ReviewedProgram {
    /// The row's name when a server may take it, otherwise empty, as
    /// [`Reviewed::name`].
    pub name: String,
    pub program: Program,
}

/// The server an import fills the form with.
#[derive(Debug)]
pub enum Chosen {
    Server(Reviewed),
    Program(ReviewedProgram),
}

impl Chosen {
    fn name(&self) -> &str {
        match self {
            Self::Server(server) => &server.name,
            Self::Program(program) => &program.name,
        }
    }
}

/// What the page shows under its paste field.
#[derive(Debug, Default)]
enum Shown {
    #[default]
    Nothing,
    PickerProblem(&'static str),
    /// What was read and hasn't filled the form: why it can't, or the
    /// servers to pick from.
    Read(Read),
    /// The name of the server that filled the form, perhaps empty.
    Filled(String),
}

/// The paste field of one opening. Every change counts as a new revision, so
/// a file's text that arrives after the person pasted or picked something is
/// erased unread.
#[derive(Debug)]
pub struct Import {
    /// No other opening in this run of the app has it, so a file read for
    /// one never lands in another.
    id: u64,
    revision: u64,
    shown: Shown,
}

impl Default for Import {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            revision: 0,
            shown: Shown::Nothing,
        }
    }
}

/// A file being read for one opening at one revision ([`Import::file_opened`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileTicket {
    page: u64,
    revision: u64,
}

impl Import {
    /// The servers to pick one of, when the last import named several.
    pub fn rows(&self) -> &[Row] {
        match &self.shown {
            Shown::Read(Read::Rows(rows)) if rows.len() > 1 => rows,
            _ => &[],
        }
    }

    /// Why the last import filled in nothing.
    pub fn problem(&self) -> Option<&'static str> {
        match &self.shown {
            Shown::Read(read) => read.said(),
            Shown::PickerProblem(words) => Some(words),
            _ => None,
        }
    }

    /// What the page says once the form is filled in.
    pub fn filled(&self) -> Option<String> {
        match &self.shown {
            Shown::Filled(name) if name.is_empty() => {
                Some("Filled in from the configuration.".to_owned())
            }
            Shown::Filled(name) => Some(format!("Filled in from the configuration: {name}.")),
            _ => None,
        }
    }

    /// Whether nothing was imported, or it was cleared since.
    pub fn is_empty(&self) -> bool {
        matches!(self.shown, Shown::Nothing)
    }

    fn show(&mut self, shown: Shown) {
        self.revision += 1;
        self.shown = shown;
    }

    /// Takes what was read. The only server in it comes back at once, and
    /// nothing of it stays here but its name.
    fn took(&mut self, read: Read) -> Option<Chosen> {
        self.show(Shown::Read(read));
        match &self.shown {
            Shown::Read(Read::Rows(rows)) if rows.len() == 1 => self.pick(0),
            _ => None,
        }
    }

    /// The person pasted `text`: it is read, then erased, and what it named
    /// replaces whatever was read before. What comes back fills the form.
    pub fn paste(&mut self, text: Zeroizing<String>) -> Option<Chosen> {
        self.took(read(text))
    }

    /// Open file… was pressed: the file's text, when it comes, belongs to
    /// this opening as it is now.
    pub fn file_opened(&self) -> FileTicket {
        FileTicket {
            page: self.id,
            revision: self.revision,
        }
    }

    pub fn clear_picker_problem(&mut self) {
        if matches!(self.shown, Shown::PickerProblem(_)) {
            self.clear();
        }
    }

    pub fn picker_failed(&mut self, ticket: FileTicket, words: &'static str) {
        if ticket == self.file_opened() {
            self.show(Shown::PickerProblem(words));
        }
    }

    /// A file's bytes arrived for `ticket`. They are read as pasted text is
    /// when nothing changed since the file was asked for; otherwise they are
    /// erased unread and the newer input stays.
    pub fn file_read(&mut self, ticket: FileTicket, bytes: Zeroizing<Vec<u8>>) -> Option<Chosen> {
        if ticket != self.file_opened() {
            return None;
        }
        self.took(read_bytes(bytes))
    }

    /// The person picked the server at `index`, which fills the form. Every
    /// other one is erased with its keys: another needs a new paste or file.
    pub fn pick(&mut self, index: usize) -> Option<Chosen> {
        let Shown::Read(Read::Rows(rows)) = &mut self.shown else {
            return None;
        };
        if !rows.get(index).is_some_and(Row::takes) {
            return None;
        }
        let row = rows.swap_remove(index);
        let name = imported_name(&row.name);
        let chosen = match (row.entry, row.program) {
            (Entry::Http(http), _) => Chosen::Server(Reviewed {
                name,
                url: http.url,
                header: http.header,
            }),
            (_, Some(program)) => Chosen::Program(ReviewedProgram { name, program }),
            // Only a row with one of the two is taken.
            (_, None) => return None,
        };
        self.show(Shown::Filled(chosen.name().to_owned()));
        Some(chosen)
    }

    /// Erases whatever was read, as when the person goes on to the next page.
    pub fn clear(&mut self) {
        self.show(Shown::Nothing);
    }
}

/// Reads the top level: one object with exactly one `mcpServers`.
struct Top;

impl<'de> DeserializeSeed<'de> for Top {
    type Value = Vec<Row>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Vec<Row>, D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Top {
    type Value = Vec<Row>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object with mcpServers")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Vec<Row>, A::Error> {
        let mut servers = None;
        while let Some(key) = map.next_key::<String>()? {
            if key != "mcpServers" {
                map.next_value::<IgnoredAny>()?;
                continue;
            }
            if servers.is_some() {
                return Err(A::Error::custom("mcpServers twice"));
            }
            servers = Some(map.next_value_seed(Servers)?);
        }
        servers.ok_or_else(|| A::Error::custom("no mcpServers"))
    }
}

/// Reads `mcpServers`: an object, each member one row.
struct Servers;

impl<'de> DeserializeSeed<'de> for Servers {
    type Value = Vec<Row>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Vec<Row>, D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Servers {
    type Value = Vec<Row>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object of servers")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Vec<Row>, A::Error> {
        let mut rows = Vec::new();
        while let Some(name) = map.next_key::<String>()? {
            let (entry, program) = map.next_value_seed(EntrySeed)?;
            rows.push(Row {
                name,
                entry,
                program,
            });
        }
        Ok(rows)
    }
}

/// Answers every kind of value that isn't an object with `$value`, reading
/// any array through to its end so the parse goes on after it.
macro_rules! not_an_object {
    ($de:lifetime, $value:expr) => {
        fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
            Ok($value)
        }
        fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
            Ok($value)
        }
        fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
            Ok($value)
        }
        fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
            Ok($value)
        }
        fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
            Ok($value)
        }
        fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            Ok($value)
        }
        fn visit_seq<A: SeqAccess<$de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            while seq.next_element::<IgnoredAny>()?.is_some() {}
            Ok($value)
        }
    };
}

/// Reads one member of `mcpServers`: what the row is, and its program when
/// the stdio form can take it.
struct EntrySeed;

impl<'de> DeserializeSeed<'de> for EntrySeed {
    type Value = (Entry, Option<Program>);

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

/// What one row's members came to, before the row is judged. A program's
/// members stay in the text they were read from until the row is known to
/// hold nothing else, so none of a row that can't be chosen is copied.
#[derive(Default)]
struct Members<'a> {
    repeated: bool,
    url: Option<Value>,
    kind: Option<Value>,
    headers: Option<Option<Header>>,
    command: Option<&'a RawValue>,
    args: Option<&'a RawValue>,
    env: Option<&'a RawValue>,
    cwd: Option<&'a RawValue>,
    /// A member that would choose the program's sandbox.
    sandbox: bool,
    other: bool,
}

impl Members<'_> {
    fn judge(self) -> (Entry, Option<Program>) {
        if self.repeated {
            (Entry::Unsupported, None)
        } else if self.command.is_some() && self.url.is_none() {
            (Entry::Local, self.program())
        } else {
            (self.server(), None)
        }
    }

    /// The program of a row with a `command`, when the row holds nothing the
    /// stdio form would have to leave out.
    fn program(self) -> Option<Program> {
        if self.other || self.headers.is_some() || self.kind.is_some_and(|kind| kind != STDIO_TYPE)
        {
            return None;
        }
        let command = text(self.command?).filter(|command| !command.is_empty())?;
        let args = match self.args {
            None => Zeroizing::default(),
            Some(args) => texts(args)?,
        };
        let cwd = match self.cwd {
            None => None,
            Some(cwd) => Some(text(cwd).filter(|cwd| absolute(cwd))?),
        };
        let env = match self.env {
            None => Vec::new(),
            Some(env) => variables(env)?,
        };
        Some(Program {
            command,
            args,
            cwd,
            env,
        })
    }

    /// The server at an address of a row that isn't a program's.
    fn server(self) -> Entry {
        let url = match self.url {
            Some(Value::String(url)) if self.command.is_none() && address_ok(&url) => url,
            _ => return Entry::Unsupported,
        };
        let transport = match self.kind {
            None => None,
            Some(Value::String(kind)) if kind == HTTP_TYPES[0] => Some(Transport::Http),
            Some(Value::String(kind)) if kind == HTTP_TYPES[1] => Some(Transport::StreamableHttp),
            Some(_) => return Entry::Unsupported,
        };
        let header = match self.headers {
            None => None,
            Some(Some(header)) => Some(header),
            Some(None) => return Entry::Unsupported,
        };
        let program = self.args.is_some() || self.env.is_some() || self.cwd.is_some();
        if program || self.sandbox || self.other {
            return Entry::Unsupported;
        }
        Entry::Http(Http {
            url,
            transport,
            header,
        })
    }
}

/// `raw` as text, or none when it is anything else.
fn text(raw: &RawValue) -> Option<String> {
    serde_json::from_str(raw.get()).ok()
}

/// `raw` as a list that holds text alone, or none.
fn texts(raw: &RawValue) -> Option<Zeroizing<Vec<String>>> {
    let list: Vec<&RawValue> = serde_json::from_str(raw.get()).ok()?;
    let mut texts = Zeroizing::new(Vec::with_capacity(list.len()));
    for item in list {
        texts.push(text(item)?);
    }
    Some(texts)
}

/// `raw` as an object of environment variables, each text under a name of
/// its own that a variable may have, or none.
fn variables(raw: &RawValue) -> Option<Vec<Variable>> {
    let Pairs(pairs) = serde_json::from_str(raw.get()).ok()?;
    let mut named = HashSet::new();
    let mut variables = Vec::with_capacity(pairs.len());
    for (name, value) in pairs {
        if !variable_name_ok(&name) || !named.insert(name.clone()) {
            return None;
        }
        let value = Secret(Zeroizing::new(text(value)?));
        variables.push(Variable { name, value });
    }
    Some(variables)
}

/// An object's members in order, two of the same name both kept.
struct Pairs<'a>(Vec<(String, &'a RawValue)>);

impl<'de> Deserialize<'de> for Pairs<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Members;

        impl<'de> Visitor<'de> for Members {
            type Value = Pairs<'de>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Pairs<'de>, A::Error> {
                let mut pairs = Vec::new();
                while let Some(pair) = map.next_entry()? {
                    pairs.push(pair);
                }
                Ok(Pairs(pairs))
            }
        }

        deserializer.deserialize_map(Members)
    }
}

impl<'de> Visitor<'de> for EntrySeed {
    type Value = (Entry, Option<Program>);

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a server")
    }

    not_an_object!('de, (Entry::Unsupported, None));

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut named = HashSet::new();
        let mut members = Members::default();
        while let Some(key) = map.next_key::<String>()? {
            if !named.insert(key.clone()) {
                members.repeated = true;
            }
            match key.as_str() {
                "url" => members.url = Some(map.next_value()?),
                "type" => members.kind = Some(map.next_value()?),
                "headers" => members.headers = Some(map.next_value_seed(HeadersSeed)?),
                "command" => members.command = Some(map.next_value()?),
                "args" => members.args = Some(map.next_value()?),
                "env" => members.env = Some(map.next_value()?),
                "cwd" => members.cwd = Some(map.next_value()?),
                "access" | "folders" | "sandbox" => {
                    map.next_value::<IgnoredAny>()?;
                    members.sandbox = true;
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                    members.other = true;
                }
            }
        }
        Ok(members.judge())
    }
}

/// Reads `headers`: exactly one member, a header this app can send.
struct HeadersSeed;

impl<'de> DeserializeSeed<'de> for HeadersSeed {
    type Value = Option<Header>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Option<Header>, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for HeadersSeed {
    type Value = Option<Header>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("one header")
    }

    not_an_object!('de, None);

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Option<Header>, A::Error> {
        let mut headers = Vec::new();
        while let Some(name) = map.next_key::<String>()? {
            let value = map.next_value_seed(SecretSeed)?;
            headers.push((name, value));
        }
        // Two or more are never cut down to one, and none is no header.
        let Ok([(name, Some(value))]) = <[_; 1]>::try_from(headers) else {
            return Ok(None);
        };
        Ok((header_name_ok(&name) && header_value_ok(&value.0)).then_some(Header { name, value }))
    }
}

/// Reads a header's value: text, kept only as a [`Secret`].
struct SecretSeed;

impl<'de> DeserializeSeed<'de> for SecretSeed {
    type Value = Option<Secret>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Option<Secret>, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for SecretSeed {
    type Value = Option<Secret>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a header's value")
    }

    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(None)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(None)
    }

    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(Some(Secret(Zeroizing::new(value.to_owned()))))
    }

    fn visit_string<E: serde::de::Error>(self, value: String) -> Result<Self::Value, E> {
        Ok(Some(Secret(Zeroizing::new(value))))
    }
}

#[cfg(test)]
mod tests;
