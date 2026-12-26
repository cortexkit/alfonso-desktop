//! What each tool's row says, what a call counts as in a stretch's line,
//! and which of the settings' kinds it is.
//!
//! Some modules publish them with their tool, as some already publish a
//! row's template. For the others this app has its own words for the tools
//! it knows (`fixtures/rune-chat/README.md` shows every form). A tool not
//! listed here shows by its name. In a
//! stretch's line, a call whose view serves a `summary` is worded by the
//! shared chat library instead ([`summarised`]).
//!
//! A call's row is made from what the Alfonso asked of the tool (the call's
//! input). How a call ended beyond failing or not (a command's exit code,
//! the lines an edit changed) is in the call's record, which this app
//! doesn't read yet. The one record a row takes words from is a resumed
//! web search's, whose input names no query ([`WEB_SEARCH`]).

use std::borrow::Cow;

use serde_json::{Map, Value};

use crate::paths::{self, Root};
use crate::resumed;
use crate::summed::{self, Words, WorkKind};
use crate::tool_label::view_key;
use crate::transcript::CallFacts;

use super::items::{Body, Call, Note, Sign, Sum, Tone, Trailing};
use crate::chat_levels::Kind;

/// A call's input, as its tool was given it.
pub type Input = Map<String, Value>;

/// The title of a web search whose input names no query: one resumed
/// after its spending was approved, until its own stored record names the
/// query.
pub const WEB_SEARCH: &str = "Web search";

/// What a call's row says.
pub struct Row {
    pub icon: Sign,
    pub title: String,
    /// What the row says while its call runs, for a row whose title is an
    /// action ("Start a worker") rather than a name; `None` makes the words
    /// from `sum.verb` and the title.
    working: Option<String>,
    pub subtitle: String,
    /// The title is code.
    pub mono: bool,
    /// The title is a file's name.
    pub cut_middle: bool,
    pub trailing: Option<Trailing>,
    pub body: Option<Body>,
}

impl Row {
    fn new(icon: Sign, title: impl Into<String>) -> Row {
        Row {
            icon,
            title: title.into(),
            working: None,
            subtitle: String::new(),
            mono: false,
            cut_middle: false,
            trailing: None,
            body: None,
        }
    }

    fn working(mut self, words: &str) -> Row {
        self.working = Some(words.to_string());
        self
    }

    fn subtitle(mut self, subtitle: impl Into<String>) -> Row {
        self.subtitle = subtitle.into();
        self
    }

    fn mono(mut self, mono: bool) -> Row {
        self.mono = mono;
        self
    }

    /// A quiet note at the row's end, when there is one to make.
    fn note(mut self, words: String) -> Row {
        if !words.is_empty() {
            self.trailing = Some(Trailing::Text(Note::new(words, Tone::Muted)));
        }
        self
    }
}

/// A string member of `input`, or nothing.
fn word<'a>(input: &'a Input, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// Whether a `codemode` call ran no program and only read on in the result
/// of one that ran before, which it names.
fn reads_on(input: &Input) -> bool {
    input.get("code").is_none() && input.get("run_id").is_some()
}

/// A path with the person's home folder written `~`, whichever system the path
/// is from.
pub fn home(path: &str) -> String {
    for root in ["/Users/", "/home/"] {
        if let Some(rest) = path.strip_prefix(root)
            && let Some((_, inside)) = rest.split_once('/')
        {
            return format!("~/{inside}");
        }
    }
    // `C:\Users\ada\…`
    if paths::root(path) == Some(Root::Drive) {
        let (drive, inside) = path.split_at(3);
        let mut parts = inside.splitn(3, ['/', '\\']);
        if parts
            .next()
            .is_some_and(|users| users.eq_ignore_ascii_case("Users"))
            && parts.next().is_some_and(|name| !name.is_empty())
            && let Some(inside) = parts.next()
        {
            return format!("~{}{inside}", &drive[2..]);
        }
    }
    path.to_string()
}

fn file_name(path: &str) -> String {
    paths::name(path).to_string()
}

/// The folder a file is in, with the person's home folder written `~`.
fn folder(path: &str) -> String {
    let (Some(folder), name) = paths::split(path) else {
        return String::new();
    };
    // The home folder itself is only known by what lies in it.
    let shown = home(path);
    match shown[..shown.len() - name.len()].strip_suffix(['/', '\\']) {
        Some(shown) if shown.starts_with('~') => shown.to_string(),
        _ => folder.to_string(),
    }
}

/// The first line of `text` that holds anything.
pub(super) fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// How many outputs a list such as "3-5,8,12-15" names.
fn named(list: &str) -> usize {
    list.split(',')
        .filter(|piece| !piece.is_empty())
        .map(|piece| match piece.split_once('-') {
            Some((from, to)) => match (from.trim().parse::<usize>(), to.trim().parse::<usize>()) {
                (Ok(from), Ok(to)) if to >= from => to - from + 1,
                _ => 1,
            },
            None => 1,
        })
        .sum()
}

/// The path a file tool was given.
fn path(input: &Input) -> &str {
    PATH_FIELDS
        .into_iter()
        .map(|key| word(input, key))
        .find(|path| !path.is_empty())
        .unwrap_or_default()
}

const PATH_FIELDS: [&str; 3] = ["filePath", "path", "target"];
const PATCH_FIELDS: [&str; 3] = ["patchText", "patch", "input"];

/// A file's row: its name, then its folder.
fn file(icon: Sign, path: &str) -> Row {
    let mut row = Row::new(icon, file_name(path)).subtitle(folder(path));
    row.cut_middle = true;
    row
}

/// The files a patch names, in its order. AFT's `patch` takes the text as
/// `patchText`; other runners' `apply_patch` as `patch` or `input`. A moved
/// file counts once, by the name it had.
fn patched_files(input: &Input) -> Vec<String> {
    let text = PATCH_FIELDS
        .into_iter()
        .map(|key| word(input, key))
        .find(|text| !text.is_empty())
        .unwrap_or_default();
    let mut files: Vec<String> = Vec::new();
    for line in text.lines() {
        let named = ["*** Update File:", "*** Add File:", "*** Delete File:"]
            .into_iter()
            .find_map(|mark| line.strip_prefix(mark))
            .map(str::trim);
        if let Some(path) = named
            && !path.is_empty()
            && !files.iter().any(|held| held == path)
        {
            files.push(path.to_string());
        }
    }
    files
}

/// The unshortened path behind a heading that names one file.
pub fn file_path<'a>(tool: &str, input: &'a Input, truncated: &[String]) -> Option<Cow<'a, str>> {
    let tool = view_key(tool);
    let fields: &[&str] = match tool {
        "read" | "edit" | "write" => &PATH_FIELDS,
        "patch" | "apply_patch" => &PATCH_FIELDS,
        "aft_outline" => &["target"],
        "aft_import" => &["path"],
        _ => return None,
    };
    if truncated.iter().any(|field| {
        field
            .strip_prefix('/')
            .is_some_and(|field| fields.contains(&field))
    }) {
        return None;
    }
    let path = match tool {
        "read" | "edit" | "write" => Cow::Borrowed(path(input)),
        "aft_outline" => Cow::Borrowed(word(input, "target")),
        "aft_import" => Cow::Borrowed(word(input, "path")),
        _ => {
            let [path]: [String; 1] = patched_files(input).try_into().ok()?;
            Cow::Owned(path)
        }
    };
    (!matches!(path.as_ref(), "" | "." | "..") && !path.ends_with(['/', '\\'])).then_some(path)
}

/// A patch's row, the same as an edit's: one file by its name and folder,
/// several by their count and the folder they share.
fn patch(files: &[String]) -> Row {
    match files {
        [] => Row::new(Sign::Pencil, "Patch"),
        [only] => file(Sign::Pencil, only),
        several => {
            let folders: Vec<String> = several.iter().map(|path| folder(path)).collect();
            let separators = paths::separators(&several[0]);
            let mut shared: Vec<&str> = folders[0].split(separators).collect();
            for other in &folders[1..] {
                let parts: Vec<&str> = other.split(separators).collect();
                let same = shared
                    .iter()
                    .zip(&parts)
                    .take_while(|(a, b)| a == b)
                    .count();
                shared.truncate(same);
            }
            // Joined as the first path writes it.
            let between = folders[0].matches(separators).next().unwrap_or("/");
            let mut row = Row::new(Sign::Pencil, count(several.len(), "file", "files"))
                .subtitle(shared.join(between));
            row.cut_middle = true;
            row
        }
    }
}

/// Whom the `ask` calls in a chat go to, which the rows of those calls
/// name. An Alfonso's own chat asks the person, so its rows say "you". A
/// worker's transcript asks the Alfonso that launched the worker (a
/// Fonso), by its name, or as "its Fonso" while that name isn't known.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum AskTo {
    #[default]
    Person,
    Fonso(String),
    UnknownFonso,
}

impl AskTo {
    /// Who is asked, as a row names them after a verb: "Asked {who}".
    fn who(&self) -> &str {
        match self {
            Self::Person => "you",
            Self::Fonso(name) => name,
            Self::UnknownFonso => "its Fonso",
        }
    }

    /// The title of an answer appended to an ask: a note on it came from
    /// whoever was asked, and the call answers that note.
    fn answered_note(&self) -> String {
        match self {
            Self::Person => "Answered your note on the ask".into(),
            asked => format!("Answered {}'s note", asked.who()),
        }
    }
}

/// The row of a call of `tool` with `input`, in a chat whose asks go to
/// `ask_to`.
pub fn row(tool: &str, input: &Input, ask_to: &AskTo) -> Row {
    let action = word(input, "action");
    let row = match view_key(tool) {
        "bash" => {
            let described = word(input, "description");
            Row::new(
                Sign::Terminal,
                if described.is_empty() {
                    first_line(word(input, "command"))
                } else {
                    described
                },
            )
            .mono(described.is_empty())
        }
        "edit" | "write" => file(Sign::Pencil, path(input)),
        "patch" | "apply_patch" => patch(&patched_files(input)),
        "read" => {
            let lines = match (
                input.get("startLine").and_then(Value::as_u64),
                input.get("endLine").and_then(Value::as_u64),
            ) {
                (Some(from), Some(to)) => format!("lines {from}\u{2013}{to}"),
                (Some(from), None) => format!("lines {from}\u{2013}"),
                _ => String::new(),
            };
            file(Sign::FileText, path(input)).note(lines)
        }
        "grep" => {
            let within = match word(input, "include") {
                "" => file_name(word(input, "path")),
                include => include.to_string(),
            };
            Row::new(Sign::Search, word(input, "pattern"))
                .mono(true)
                .subtitle(within)
        }
        "glob" => Row::new(Sign::FolderSearch, word(input, "pattern")).mono(true),
        "aft_search" => match word(input, "query") {
            "" => Row::new(Sign::Search, word(input, "pattern")).mono(true),
            query => Row::new(Sign::Search, query),
        },
        "aft_outline" => {
            // One target, or several, of which the row names the first.
            let target = match input.get("target") {
                Some(Value::Array(several)) => {
                    several.first().and_then(Value::as_str).unwrap_or_default()
                }
                Some(Value::String(one)) => one,
                _ => "",
            };
            file(Sign::Outline, target)
        }
        "aft_zoom" => Row::new(Sign::Outline, "Read a symbol"),
        "code_search" => Row::new(Sign::Search, word(input, "query"))
            .mono(true)
            .subtitle(word(input, "repo")),
        "web_search" if resumed::resumes_only(input) => Row::new(Sign::Globe, WEB_SEARCH),
        "web_search" => Row::new(Sign::Globe, word(input, "query")),
        "sidekick" => {
            let tasks = input
                .get("tasks")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            Row::new(
                Sign::Telescope,
                match word(input, "title") {
                    "" => "Research",
                    title => title,
                },
            )
            .note(count(tasks, "task", "tasks"))
        }
        "work" => {
            let (title, working) = match action {
                "run" => ("Start a worker".into(), "Starting a worker"),
                "settle" => (
                    "Accept a worker's delivery".into(),
                    "Accepting a worker's delivery",
                ),
                "reject" => (
                    "Reject a worker's delivery".into(),
                    "Rejecting a worker's delivery",
                ),
                "show" => (
                    "Read a worker's delivery".into(),
                    "Reading a worker's delivery",
                ),
                "prompt" => ("Answer a worker".into(), "Answering a worker"),
                "wait" => ("Wait for a worker".into(), "Waiting for a worker"),
                "cancel" => ("Stop a worker".into(), "Stopping a worker"),
                "list" => ("List delegated work".into(), "Listing delegated work"),
                other => (format!("Work: {other}"), "Managing workers"),
            };
            Row::new(Sign::Hammer, title)
                .working(working)
                .subtitle(match word(input, "title") {
                    "" => word(input, "id"),
                    title => title,
                })
        }
        "board" => {
            let changes = input.get("ops").and_then(Value::as_array).map(Vec::len);
            Row::new(
                Sign::Board,
                if word(input, "verb") == "show" {
                    "Read the board"
                } else {
                    "Update the board"
                },
            )
            .note(changes.map_or(String::new(), |n| count(n, "change", "changes")))
        }
        "ctx_reduce" => Row::new(Sign::Stamp, "Stamp old outputs").note(count(
            named(word(input, "drop")),
            "output",
            "outputs",
        )),
        "ctx_memory" => {
            let (title, working) = match action {
                "write" => ("Save a memory", "Saving a memory"),
                "accept" => (
                    "Accept a proposed memory change",
                    "Accepting a proposed memory change",
                ),
                "keep" => ("Keep a memory unchanged", "Keeping a memory unchanged"),
                "update" => ("Update a memory", "Updating a memory"),
                "archive" => ("Archive a memory", "Archiving a memory"),
                "merge" => ("Merge memories", "Merging memories"),
                "get" => ("Look up memories", "Looking up memories"),
                // An action this build doesn't know. Its name is the tool's
                // own word, not one a person reads, so the row doesn't show it.
                _ => ("Manage memories", "Managing memories"),
            };
            Row::new(Sign::Bookmark, title)
                .working(working)
                .subtitle(first_line(word(input, "content")))
        }
        "ctx_search" => Row::new(Sign::FileSearch, word(input, "query")),
        "ctx_expand" => Row::new(Sign::FileSearch, "Read older history"),
        "ctx_note" => {
            // One tool reads, writes, rewrites and dismisses notes, so the
            // words follow the action the call names.
            let (title, working) = match action {
                "read" => ("Read notes", "Reading notes"),
                "update" => ("Update a note", "Updating a note"),
                "dismiss" => ("Dismiss notes", "Dismissing notes"),
                _ => ("Note", "Writing a note"),
            };
            Row::new(Sign::Bookmark, title)
                .working(working)
                .subtitle(first_line(word(input, "content")))
        }
        "bash_status" => Row::new(Sign::Terminal, "Check a background command")
            .working("Checking a background command")
            .subtitle(word(input, "taskId")),
        "bash_watch" => Row::new(Sign::Terminal, "Wait for a background command")
            .working("Waiting for a background command")
            .subtitle(word(input, "taskId")),
        "bash_kill" => Row::new(Sign::Terminal, "Stop a background command")
            .working("Stopping a background command")
            .subtitle(word(input, "taskId")),
        "room" => {
            let mut row = Row::new(
                Sign::Messages,
                match action {
                    "post" if input.get("urgent").and_then(Value::as_bool) == Some(true) => {
                        "Room post \u{b7} urgent"
                    }
                    "post" => "Room post",
                    "create" => "Opened a room",
                    "invite" => "Invited to a room",
                    "join" => "Joined a room",
                    "leave" => "Left a room",
                    "adjourn" => "Closed a room",
                    "mute" => "Muted a room",
                    "unmute" => "Unmuted a room",
                    _ => "Listed rooms",
                },
            );
            if action == "create" {
                row = row.subtitle(word(input, "title"));
            }
            if action == "post" {
                row = row.working("Posting in a room");
                row.body = Some(Body {
                    text: word(input, "text").to_string(),
                    ..Body::default()
                });
            }
            row
        }
        "room_wait" => Row::new(Sign::Messages, "Read a room"),
        // The working line comes from the title ([`doing`]): "Asked Clio"
        // reads "Asking Clio" while the call runs.
        "ask" => Row::new(
            Sign::Question,
            match action {
                "update" => "Updated the ask".into(),
                "append" => ask_to.answered_note(),
                "dismiss" => "Closed the ask".into(),
                "list" => "Listed asks".into(),
                "read" => "Read an ask".into(),
                _ => format!("Asked {}", ask_to.who()),
            },
        ),
        "computer_use" => {
            let (icon, title): (Sign, String) = match action {
                "read_state" => (Sign::AppWindow, "Read app".into()),
                "press_element" | "press_point" => (Sign::Pointer, "Press".into()),
                "write_text" | "type" => (Sign::Keyboard, "Type".into()),
                "keys" => (Sign::Keyboard, "Press keys".into()),
                "takeover_move" => (Sign::Pointer, "Move pointer".into()),
                "takeover_drag" => (Sign::Pointer, "Drag".into()),
                "takeover_scroll" => (Sign::Pointer, "Scroll".into()),
                "wait" => (Sign::Timer, "Wait".into()),
                "list_apps" => (Sign::AppWindow, "List apps".into()),
                "open_app" => (Sign::AppWindow, "Open app".into()),
                other => (Sign::Monitor, other.replace('_', " ")),
            };
            let target = match word(input, "target") {
                "" => word(input, "app"),
                target => target,
            };
            // An app named by its identifier shows the identifier's last word.
            let app = if !target.contains(' ') && target.contains('.') {
                target.rsplit('.').next().unwrap_or_default()
            } else {
                target
            };
            Row::new(icon, title).subtitle(app)
        }
        "codemode" => {
            let (title, working) = match word(input, "description") {
                "" if reads_on(input) => (
                    "Read more of a program\u{2019}s result",
                    "Reading more of a program\u{2019}s result",
                ),
                "" => ("Run a program", "Running a program"),
                described => (described, described),
            };
            Row::new(Sign::Braces, title).working(working)
        }
        "flow" => {
            let about = input
                .get("params")
                .and_then(|params| params.get("at"))
                .and_then(Value::as_str)
                .into_iter()
                .chain([word(input, "flow_id"), word(input, "template")])
                .find(|about| !about.is_empty())
                .unwrap_or_default();
            let (title, working) = if word(input, "template") == "remind-at" {
                ("Set a reminder".into(), "Setting a reminder")
            } else {
                (format!("Flow: {action}"), "Managing flows")
            };
            Row::new(Sign::Timer, title)
                .working(working)
                .subtitle(about)
        }
        "notify" => Row::new(Sign::Bell, "Notify")
            .working("Sending a notice")
            .subtitle(word(input, "title")),
        "knowhow" => Row::new(Sign::Book, "Look up a how-to")
            .working("Looking up a how-to")
            .subtitle(match word(input, "query") {
                "" => word(input, "id"),
                query => query,
            }),
        "peer_inbox" => match action {
            "discard" => {
                Row::new(Sign::Messages, "Discard a message").working("Discarding a message")
            }
            _ => Row::new(Sign::Messages, "Read messages"),
        },
        "peer_list" => Row::new(Sign::People, "List Fonsos").working("Listing Fonsos"),
        // One tool starts a consult and manages the ones running, so the
        // words follow the action the call names.
        "athena" => {
            let (title, working) = match action {
                "list" => ("List consults", "Listing consults"),
                "show" => ("Read a consult", "Reading a consult"),
                "pause" => ("Pause a consult", "Pausing a consult"),
                "resume" => ("Resume a consult", "Resuming a consult"),
                "cancel" => ("Stop a consult", "Stopping a consult"),
                _ => ("Ask the panel", "Asking the panel"),
            };
            Row::new(Sign::People, title)
                .working(working)
                .subtitle(first_line(word(input, "prompt")))
        }
        // A tool this app has no words for: its name, and the first thing
        // it was given that is words.
        _ => Row::new(Sign::Wrench, tool).subtitle(first_line(
            input.values().find_map(Value::as_str).unwrap_or_default(),
        )),
    };
    // No row is without a title.
    if row.title.is_empty() {
        Row {
            title: tool.to_string(),
            ..row
        }
    } else {
        row
    }
}

/// When a rule sorts one tool's calls by what they were asked to do: the
/// input field the rule reads, and the values that take the rule's kind.
/// A rule with no condition takes every call of its tool.
pub(super) struct KindWhen {
    pub field: &'static str,
    pub any_of: &'static [&'static str],
}

/// One rule sorting tool calls into a kind. Rules are tried in order: the
/// first rule whose tool matches and whose condition holds wins, then a
/// rule for the same tool with no condition, then Other tools. A tool
/// whose kind changes with what it is asked to do has its conditional
/// rule just before its unconditional one.
pub(super) struct KindRule {
    pub tool: &'static str,
    pub when: Option<KindWhen>,
    pub kind: Kind,
}

/// The kind each tool's calls take. The shell and file tools and the
/// worker and room tools take the kinds their owners named; the kinds of
/// the remaining tools are this app's guess. The phone app pins a copy of
/// this table (`fixtures/chat-levels-v1/tool-kinds.json`) and sorts its
/// own calls with it, so a change here regenerates that file. It looks each
/// name up as it comes, so a renamed tool has a row under both names, where
/// this app asks for the first name only ([`view_key`]).
pub(super) const KIND_RULES: &[KindRule] = &[
    KindRule {
        tool: "bash",
        when: None,
        kind: Kind::Shell,
    },
    KindRule {
        tool: "bash_watch",
        when: None,
        kind: Kind::Shell,
    },
    KindRule {
        tool: "bash_kill",
        when: None,
        kind: Kind::Shell,
    },
    KindRule {
        tool: "bash_write",
        when: None,
        kind: Kind::Shell,
    },
    KindRule {
        tool: "edit",
        when: None,
        kind: Kind::Edits,
    },
    KindRule {
        tool: "write",
        when: None,
        kind: Kind::Edits,
    },
    KindRule {
        tool: "patch",
        when: None,
        kind: Kind::Edits,
    },
    KindRule {
        tool: "apply_patch",
        when: None,
        kind: Kind::Edits,
    },
    KindRule {
        tool: "aft_delete",
        when: None,
        kind: Kind::Edits,
    },
    KindRule {
        tool: "delete",
        when: None,
        kind: Kind::Edits,
    },
    KindRule {
        tool: "aft_move",
        when: None,
        kind: Kind::Edits,
    },
    KindRule {
        tool: "move",
        when: None,
        kind: Kind::Edits,
    },
    KindRule {
        tool: "ast_grep_replace",
        when: None,
        kind: Kind::Edits,
    },
    KindRule {
        tool: "ast_replace",
        when: None,
        kind: Kind::Edits,
    },
    KindRule {
        tool: "aft_import",
        when: None,
        kind: Kind::Edits,
    },
    KindRule {
        tool: "read",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "grep",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "glob",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "aft_search",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "search",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "aft_outline",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "outline",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "aft_zoom",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "zoom",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "aft_callgraph",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "callgraph",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "aft_inspect",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "inspect",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "aft_conflicts",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "conflicts",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "ast_grep_search",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "ast_search",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "web_search",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "code_search",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "github_code_search",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "ctx_search",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "ctx_expand",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "knowhow",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "room_wait",
        when: None,
        kind: Kind::Reads,
    },
    KindRule {
        tool: "sidekick",
        when: None,
        kind: Kind::Workers,
    },
    KindRule {
        tool: "athena",
        when: None,
        kind: Kind::Workers,
    },
    KindRule {
        tool: "bash_status",
        when: None,
        kind: Kind::Housekeeping,
    },
    KindRule {
        tool: "ctx_reduce",
        when: None,
        kind: Kind::Housekeeping,
    },
    KindRule {
        tool: "ctx_memory",
        when: None,
        kind: Kind::Housekeeping,
    },
    KindRule {
        tool: "ctx_note",
        when: None,
        kind: Kind::Housekeeping,
    },
    KindRule {
        tool: "board",
        when: None,
        kind: Kind::Housekeeping,
    },
    KindRule {
        tool: "inbox",
        when: None,
        kind: Kind::Housekeeping,
    },
    KindRule {
        tool: "peer_list",
        when: None,
        kind: Kind::Housekeeping,
    },
    KindRule {
        tool: "athena_view",
        when: None,
        kind: Kind::Housekeeping,
    },
    KindRule {
        tool: "ask",
        when: None,
        kind: Kind::Housekeeping,
    },
    KindRule {
        tool: "work",
        when: Some(KindWhen {
            field: "action",
            any_of: &["run", "prompt", "resume", "pause", "cancel", "wait"],
        }),
        kind: Kind::Workers,
    },
    KindRule {
        tool: "work",
        when: None,
        kind: Kind::Housekeeping,
    },
    KindRule {
        tool: "peer_inbox",
        when: Some(KindWhen {
            field: "action",
            any_of: &["read"],
        }),
        kind: Kind::Reads,
    },
    KindRule {
        tool: "peer_inbox",
        when: None,
        kind: Kind::Housekeeping,
    },
    KindRule {
        tool: "aft_safety",
        when: Some(KindWhen {
            field: "op",
            any_of: &["undo", "restore"],
        }),
        kind: Kind::Edits,
    },
    KindRule {
        tool: "safety",
        when: Some(KindWhen {
            field: "op",
            any_of: &["undo", "restore"],
        }),
        kind: Kind::Edits,
    },
    KindRule {
        tool: "aft_safety",
        when: None,
        kind: Kind::Housekeeping,
    },
    KindRule {
        tool: "safety",
        when: None,
        kind: Kind::Housekeeping,
    },
];

impl KindRule {
    fn holds(&self, input: &Input) -> bool {
        match &self.when {
            None => true,
            Some(when) => when.any_of.contains(&word(input, when.field)),
        }
    }
}

/// Which of the settings' kinds a call of `tool` with `input` is: the
/// first table rule whose tool matches and whose condition holds, or
/// Other tools when no rule matches.
pub(crate) fn kind(tool: &str, input: &Input) -> Kind {
    let tool = view_key(tool);
    KIND_RULES
        .iter()
        .find(|rule| rule.tool == tool && rule.holds(input))
        .map(|rule| rule.kind)
        .unwrap_or(Kind::Other)
}

/// The shared chat library's words for `call`, when `facts` hold a
/// `summary` of the view its runner named ([`summed::words`]). A call with
/// no key or pin, or whose view serves no summary, has none, and is worded
/// by [`sum`] and sorted by [`kind`].
pub fn summarised(call: &Call, facts: &dyn CallFacts) -> Option<Words> {
    let pinned = call.pinned.as_deref()?;
    summed::words(&pinned.tool, &pinned.key, &pinned.pin, facts)
}

/// The settings' kind for the library's kind of work: the level table
/// names the same kinds, the library's "command" being its Commands.
pub(super) fn level_kind(work: WorkKind) -> Kind {
    match work {
        WorkKind::Command => Kind::Shell,
        WorkKind::Edit => Kind::Edits,
        WorkKind::Read => Kind::Reads,
        WorkKind::Worker => Kind::Workers,
        WorkKind::Message => Kind::Sent,
        WorkKind::Housekeeping => Kind::Housekeeping,
        WorkKind::Other => Kind::Other,
    }
}

/// What a call of `tool` with `input` counts as when a stretch is folded
/// into one line.
pub fn sum(tool: &str, input: &Input) -> Sum {
    let action = word(input, "action");
    let of = |key: &str, verb: &str, noun: Option<(&str, &str)>, thing: Option<&str>| Sum {
        key: key.to_string(),
        verb: verb.to_string(),
        noun: noun.map(|(one, many)| (one.to_string(), many.to_string())),
        once: false,
        thing: thing.filter(|thing| !thing.is_empty()).map(str::to_string),
    };
    let files = |key: &str, verb: &str| of(key, verb, Some(("file", "files")), Some(path(input)));
    let once = |key: &str, verb: &str| Sum {
        once: true,
        ..of(key, verb, None, None)
    };
    match view_key(tool) {
        "read" | "aft_outline" | "aft_zoom" => files("read", "Read"),
        "edit" | "patch" | "apply_patch" => files("edit", "Edited"),
        "write" => files("write", "Wrote"),
        "bash" => of("bash", "Ran", Some(("command", "commands")), None),
        "grep" | "glob" | "aft_search" | "code_search" | "ctx_search" => {
            of("search", "Searched", Some(("time", "times")), None)
        }
        "web_search" => of("web", "Searched the web", None, None),
        "computer_use" => of("screen", "Used the computer", None, None),
        "browser_use" => of("browser", "Used the browser", None, None),
        "board" if word(input, "verb") == "show" => of("board-read", "Read the board", None, None),
        "board" => of("board", "Updated the board", None, None),
        "room" if action == "post" => of(
            "room",
            "Wrote to",
            Some(("channel", "channels")),
            Some(word(input, "room_id")),
        ),
        "room" => once("rooms", "Managed rooms"),
        "room_wait" => of(
            "room-read",
            "Read",
            Some(("channel", "channels")),
            Some(word(input, "room_id")),
        ),
        "ask" if action.is_empty() || action == "create" => {
            of("ask", "Asked", Some(("question", "questions")), None)
        }
        "ask" => of(
            "ask-update",
            "Updated",
            Some(("ask", "asks")),
            Some(word(input, "id")),
        ),
        "work" if action == "run" => of("work", "Started", Some(("worker", "workers")), None),
        "work" => once("work-manage", "Managed workers"),
        "sidekick" => of("sidekick", "Asked sidekick", None, None),
        "ctx_reduce" => once("stamp", "Stamped old outputs"),
        // Only a write saves a memory. Each other action counts as what it
        // did, so a stretch of them never reads "Saved 2 memories".
        "ctx_memory" => {
            let memories = Some(("memory", "memories"));
            match action {
                "write" => of("memory", "Saved", memories, None),
                "update" => of("memory-update", "Updated", memories, None),
                "archive" => of("memory-archive", "Archived", memories, None),
                "accept" => of(
                    "memory-accept",
                    "Accepted",
                    Some(("memory change", "memory changes")),
                    None,
                ),
                "keep" => of(
                    "memory-keep",
                    "Kept",
                    Some(("memory unchanged", "memories unchanged")),
                    None,
                ),
                // One call can merge or look up several, so these give no count.
                "merge" => once("memory-merge", "Merged memories"),
                "get" => once("memory-read", "Looked up memories"),
                _ => once("memory-manage", "Managed memories"),
            }
        }
        "bash_watch" | "bash_status" => of(
            "wait",
            "Waited on",
            Some(("command", "commands")),
            Some(word(input, "taskId")),
        ),
        "bash_kill" => of(
            "stop",
            "Stopped",
            Some(("command", "commands")),
            Some(word(input, "taskId")),
        ),
        "codemode" if reads_on(input) => {
            of("read", "Read", Some(("result part", "result parts")), None)
        }
        "codemode" => of("program", "Ran", Some(("program", "programs")), None),
        "flow" => of("flow", "Set", Some(("timer", "timers")), None),
        "notify" => of("notify", "Sent", Some(("notice", "notices")), None),
        _ => of(tool, &called(tool), None, None),
    }
}

/// What the Alfonso is doing while a call of `tool` runs, for the one line
/// a chat shows when it shows none of the work. A command's row already
/// says what it is for. Any other call says its kind's words in the
/// present, with what it acts on: "Reading layout.rs".
/// A verb in the past, as rows and summaries say it, in the present: "Read"
/// to "Reading", "Edited" to "Editing". None for a word that isn't one.
fn present(done: &str) -> Option<String> {
    let irregular = match done {
        "Ran" => Some("Running"),
        "Read" => Some("Reading"),
        "Wrote" => Some("Writing"),
        "Sent" => Some("Sending"),
        "Set" => Some("Setting"),
        _ => None,
    };
    if let Some(now) = irregular {
        return Some(now.to_string());
    }
    let starts_upper = done.chars().next().is_some_and(char::is_uppercase);
    let stem = done
        .strip_suffix("ed")
        .or_else(|| done.strip_suffix('d').filter(|s| s.ends_with('e')))?;
    starts_upper
        .then(|| format!("{}ing", stem))
        .filter(|_| stem.chars().all(char::is_alphabetic))
}

/// The words of a call to a tool this list doesn't know.
fn called(tool: &str) -> String {
    format!("Called {tool}")
}

/// Whether [`doing`] can only name the tool: because this list doesn't know it
/// ("Calling lookup"), or because what the call is about isn't known yet, and
/// its row is titled with the tool's name ("bash", "Reading read").
pub fn only_names(tool: &str, row: &Row, sum: &Sum) -> bool {
    row.working.is_none() && (row.title == tool || sum.verb == called(tool))
}

pub fn doing(tool: &str, row: &Row, sum: &Sum) -> String {
    if tool == "bash" {
        return row.title.clone();
    }
    // Some row titles describe an action rather than naming a thing. Use
    // their working words instead of adding a verb to the title.
    if let Some(working) = &row.working {
        return working.clone();
    }
    // A row titled with a sentence that starts with what was done (an ask's
    // "Asked you" or "Closed the ask", "Read a room") reads in the present
    // by itself: "Asking you", never "Asking Asked you". A file name's row
    // has no such first word.
    if let Some((done, after)) = row.title.split_once(' ')
        && let Some(now) = present(done)
    {
        return format!("{now} {after}");
    }
    let (first, rest) = sum.verb.split_once(' ').unwrap_or((&sum.verb, ""));
    let now = present(first).unwrap_or_else(|| first.to_string());
    let verb = if rest.is_empty() {
        now
    } else {
        format!("{now} {rest}")
    };
    if sum.noun.is_some() && !row.title.is_empty() {
        format!("{verb} {}", row.title)
    } else {
        verb
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(json: &str) -> Input {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn renamed_calls_keep_their_rows_and_detail_settings() {
        let args = input(r#"{"target":"src/weather.rs","query":"wind","repo":"coast/station"}"#);
        for (old, new) in [
            ("aft_search", "search"),
            ("aft_outline", "outline"),
            ("aft_zoom", "zoom"),
            ("code_search", "github_code_search"),
        ] {
            let a = row(old, &args, &AskTo::Person);
            let b = row(new, &args, &AskTo::Person);
            assert!(!a.title.is_empty() && a.title != old);
            assert_eq!(a.title, b.title, "{new}");
            assert_eq!(a.subtitle, b.subtitle, "{new}");
            assert_eq!(sum(old, &args), sum(new, &args), "{new}");
        }
        for new in [
            "inspect",
            "callgraph",
            "conflicts",
            "search",
            "zoom",
            "outline",
            "ast_search",
            "github_code_search",
        ] {
            assert_eq!(kind(new, &args), Kind::Reads, "{new}");
        }
        for new in ["move", "delete", "ast_replace"] {
            assert_eq!(kind(new, &args), Kind::Edits, "{new}");
        }
        assert_eq!(kind("safety", &input(r#"{"op":"restore"}"#)), Kind::Edits);
        assert_eq!(
            kind("safety", &input(r#"{"op":"list"}"#)),
            Kind::Housekeeping
        );
        assert_eq!(kind("import", &args), Kind::Other);
        assert_eq!(
            row("ast_replace", &args, &AskTo::Person).title,
            "ast_replace"
        );
    }

    #[test]
    fn a_file_tools_row_is_the_files_name_then_its_folder() {
        let given = input(
            r#"{"path": "/Users/ada/Work/app/src/layout.rs", "startLine": 40, "endLine": 90}"#,
        );
        let row = row("read", &given, &AskTo::Person);
        assert_eq!(row.title, "layout.rs");
        assert_eq!(row.subtitle, "~/Work/app/src");
        assert!(row.cut_middle);
        assert_eq!(
            row.trailing,
            Some(Trailing::Text(Note::new("lines 40\u{2013}90", Tone::Muted)))
        );
        assert_eq!(kind("read", &given), Kind::Reads);
        let sum = sum("read", &given);
        assert_eq!(sum.key, "read");
        assert_eq!(
            sum.thing.as_deref(),
            Some("/Users/ada/Work/app/src/layout.rs")
        );
        assert_eq!(doing("read", &row, &sum), "Reading layout.rs");
    }

    /// A Fonso on Windows names its files as Windows does, and its chat may be
    /// read on any other computer.
    #[test]
    fn a_file_from_windows_is_named_as_one_from_a_mac_is() {
        for (path, name, folder) in [
            (
                r"C:\Users\ada\Work\app\src\layout.rs",
                "layout.rs",
                r"~\Work\app\src",
            ),
            ("C:/Users/ada/Work/app/layout.rs", "layout.rs", "~/Work/app"),
            (r"C:\Users\ada\notes.md", "notes.md", "~"),
            (r"D:\Work\app\layout.rs", "layout.rs", r"D:\Work\app"),
            (r"\\office\plans\q3\a.md", "a.md", r"\\office\plans\q3"),
            (r"src\main.rs", "main.rs", "src"),
            ("/Users/ada/notes.md", "notes.md", "~"),
            (r"/Users/ada/odd/na\me", r"na\me", "~/odd"),
            ("/etc/hosts", "hosts", "/etc"),
            ("README.md", "README.md", ""),
        ] {
            let mut given = Input::new();
            given.insert("path".into(), path.into());
            let row = row("read", &given, &AskTo::Person);
            assert_eq!((row.title.as_str(), row.subtitle.as_str()), (name, folder));
            let doing = doing("read", &row, &sum("read", &given));
            assert_eq!(doing, format!("Reading {name}"));
        }
        let several = |paths: &[&str]| {
            let paths: Vec<String> = paths.iter().map(|path| (*path).to_owned()).collect();
            patch(&paths).subtitle
        };
        assert_eq!(
            several(&[
                r"C:\Users\ada\Work\app\src\a.rs",
                r"C:\Users\ada\Work\app\tests\b.rs",
            ]),
            r"~\Work\app"
        );
        assert_eq!(
            several(&["/Users/ada/Work/src/a.rs", "/Users/ada/Work/tests/b.rs"]),
            "~/Work"
        );
    }

    #[test]
    fn a_row_that_already_names_its_verb_reads_in_the_present_once() {
        let asking = input(r#"{"question": "Which name?"}"#);
        let row = super::row("ask", &asking, &AskTo::Person);
        assert_eq!(row.title, "Asked you");
        assert_eq!(doing("ask", &row, &sum("ask", &asking)), "Asking you");
        let closing = input(r#"{"action": "dismiss", "id": "ask_1"}"#);
        let row = super::row("ask", &closing, &AskTo::Person);
        assert_eq!(doing("ask", &row, &sum("ask", &closing)), "Closing the ask");
        let room = input(r#"{"room_id": "rm_1"}"#);
        let row = super::row("room_wait", &room, &AskTo::Person);
        assert_eq!(
            doing("room_wait", &row, &sum("room_wait", &room)),
            "Reading a room"
        );
    }

    /// Each `ask` action's row and working line, in a chat that asks the
    /// person, one that asks a named Fonso, and one that asks a Fonso whose
    /// name isn't loaded yet. A worker's transcript never says "you".
    #[test]
    fn an_asks_row_names_whom_the_chat_asks() {
        let person = AskTo::Person;
        let named = AskTo::Fonso("Clio".into());
        let unknown = AskTo::UnknownFonso;
        let cases: [(&str, &AskTo, &str, &str); 21] = [
            ("", &person, "Asked you", "Asking you"),
            ("create", &person, "Asked you", "Asking you"),
            (
                "append",
                &person,
                "Answered your note on the ask",
                "Answering your note on the ask",
            ),
            ("", &named, "Asked Clio", "Asking Clio"),
            ("create", &named, "Asked Clio", "Asking Clio"),
            (
                "append",
                &named,
                "Answered Clio's note",
                "Answering Clio's note",
            ),
            ("", &unknown, "Asked its Fonso", "Asking its Fonso"),
            ("create", &unknown, "Asked its Fonso", "Asking its Fonso"),
            (
                "append",
                &unknown,
                "Answered its Fonso's note",
                "Answering its Fonso's note",
            ),
            ("update", &person, "Updated the ask", "Updating the ask"),
            ("update", &named, "Updated the ask", "Updating the ask"),
            ("update", &unknown, "Updated the ask", "Updating the ask"),
            ("dismiss", &person, "Closed the ask", "Closing the ask"),
            ("dismiss", &named, "Closed the ask", "Closing the ask"),
            ("dismiss", &unknown, "Closed the ask", "Closing the ask"),
            ("list", &person, "Listed asks", "Listing asks"),
            ("list", &named, "Listed asks", "Listing asks"),
            ("list", &unknown, "Listed asks", "Listing asks"),
            ("read", &person, "Read an ask", "Reading an ask"),
            ("read", &named, "Read an ask", "Reading an ask"),
            ("read", &unknown, "Read an ask", "Reading an ask"),
        ];
        for (action, ask_to, title, working) in cases {
            let given = if action.is_empty() {
                input(r#"{"question": "Which name?"}"#)
            } else {
                input(&format!(
                    r#"{{"action": "{action}", "question": "Which name?"}}"#
                ))
            };
            let row = row("ask", &given, ask_to);
            assert_eq!(row.title, title, "{action} to {ask_to:?}");
            assert_eq!(
                doing("ask", &row, &sum("ask", &given)),
                working,
                "{action} to {ask_to:?}"
            );
            if *ask_to != AskTo::Person {
                assert!(!row.title.contains("you"), "{action} to {ask_to:?}");
            }
        }
    }

    #[test]
    fn a_stretch_of_memory_calls_counts_each_action_as_what_it_did() {
        let phrase = |action: &str, n: usize| {
            let sum = sum("ctx_memory", &input(&format!(r#"{{"action":"{action}"}}"#)));
            match &sum.noun {
                Some((one, many)) => {
                    format!("{} {n} {}", sum.verb, if n == 1 { one } else { many })
                }
                None => {
                    assert!(sum.once, "{action}: a countless phrase is said once");
                    sum.verb.clone()
                }
            }
        };
        assert_eq!(phrase("write", 2), "Saved 2 memories");
        assert_eq!(phrase("update", 1), "Updated 1 memory");
        assert_eq!(phrase("archive", 3), "Archived 3 memories");
        assert_eq!(phrase("accept", 2), "Accepted 2 memory changes");
        assert_eq!(phrase("accept", 1), "Accepted 1 memory change");
        assert_eq!(phrase("keep", 2), "Kept 2 memories unchanged");
        assert_eq!(phrase("keep", 1), "Kept 1 memory unchanged");
        assert_eq!(phrase("merge", 2), "Merged memories");
        assert_eq!(phrase("get", 2), "Looked up memories");
        assert_eq!(phrase("review_later", 2), "Managed memories");
        // Different actions fold apart: a kept memory is never counted as saved.
        let key =
            |action: &str| sum("ctx_memory", &input(&format!(r#"{{"action":"{action}"}}"#))).key;
        assert_ne!(key("write"), key("keep"));
        assert_ne!(key("accept"), key("keep"));
    }

    #[test]
    fn an_unknown_memory_action_keeps_the_generic_words() {
        let given = input(r#"{"action":"review_later"}"#);
        let row = row("ctx_memory", &given, &AskTo::Person);
        assert_eq!(row.title, "Manage memories");
        assert_eq!(
            doing("ctx_memory", &row, &sum("ctx_memory", &given)),
            "Managing memories"
        );
    }

    #[test]
    fn each_known_memory_action_names_what_it_does() {
        for (action, title, working) in [
            ("write", "Save a memory", "Saving a memory"),
            ("update", "Update a memory", "Updating a memory"),
            ("archive", "Archive a memory", "Archiving a memory"),
            ("merge", "Merge memories", "Merging memories"),
            ("get", "Look up memories", "Looking up memories"),
        ] {
            let given = input(&format!(r#"{{"action":"{action}"}}"#));
            let row = row("ctx_memory", &given, &AskTo::Person);
            assert_eq!(row.title, title, "{action}");
            assert_eq!(
                doing("ctx_memory", &row, &sum("ctx_memory", &given)),
                working,
                "{action}"
            );
        }
    }

    #[test]
    fn sentence_titled_tool_rows_have_their_own_working_words() {
        let cases = [
            ("work", r#"{"action":"run"}"#, "Starting a worker"),
            (
                "work",
                r#"{"action":"settle"}"#,
                "Accepting a worker's delivery",
            ),
            (
                "work",
                r#"{"action":"reject"}"#,
                "Rejecting a worker's delivery",
            ),
            (
                "work",
                r#"{"action":"show"}"#,
                "Reading a worker's delivery",
            ),
            ("work", r#"{"action":"prompt"}"#, "Answering a worker"),
            ("work", r#"{"action":"wait"}"#, "Waiting for a worker"),
            ("work", r#"{"action":"cancel"}"#, "Stopping a worker"),
            ("work", r#"{"action":"list"}"#, "Listing delegated work"),
            ("work", r#"{"action":"other"}"#, "Managing workers"),
            (
                "ctx_memory",
                r#"{"action":"write","content":"Remember this"}"#,
                "Saving a memory",
            ),
            ("ctx_memory", r#"{"action":"list"}"#, "Managing memories"),
            ("ctx_note", r#"{"content":"A note"}"#, "Writing a note"),
            (
                "ctx_note",
                r#"{"action":"write","content":"A note"}"#,
                "Writing a note",
            ),
            ("ctx_note", r#"{"action":"read"}"#, "Reading notes"),
            ("ctx_note", r#"{"action":"update"}"#, "Updating a note"),
            ("ctx_note", r#"{"action":"dismiss"}"#, "Dismissing notes"),
            ("athena", r#"{"prompt":"Is it right?"}"#, "Asking the panel"),
            ("athena", r#"{"action":"show"}"#, "Reading a consult"),
            ("athena", r#"{"action":"cancel"}"#, "Stopping a consult"),
            (
                "peer_inbox",
                r#"{"action":"discard"}"#,
                "Discarding a message",
            ),
            (
                "bash_status",
                r#"{"taskId":"bash_1"}"#,
                "Checking a background command",
            ),
            (
                "bash_watch",
                r#"{"taskId":"bash_1"}"#,
                "Waiting for a background command",
            ),
            (
                "bash_kill",
                r#"{"taskId":"bash_1"}"#,
                "Stopping a background command",
            ),
            (
                "room",
                r#"{"action":"post","text":"Hello"}"#,
                "Posting in a room",
            ),
            (
                "room",
                r#"{"action":"post","text":"Hello","urgent":true}"#,
                "Posting in a room",
            ),
            ("codemode", "{}", "Running a program"),
            (
                "codemode",
                r#"{"run_id":"run-1","offset":8192}"#,
                "Reading more of a program\u{2019}s result",
            ),
            (
                "codemode",
                r#"{"description":"Read the queue"}"#,
                "Read the queue",
            ),
            (
                "flow",
                r#"{"action":"create","template":"remind-at"}"#,
                "Setting a reminder",
            ),
            ("flow", r#"{"action":"list"}"#, "Managing flows"),
            ("notify", r#"{"title":"A notice"}"#, "Sending a notice"),
            ("knowhow", r#"{"query":"Help"}"#, "Looking up a how-to"),
            ("peer_list", "{}", "Listing Fonsos"),
            ("athena", r#"{"prompt":"A question"}"#, "Asking the panel"),
        ];
        for (tool, json, expected) in cases {
            let input = input(json);
            assert_eq!(
                doing(tool, &row(tool, &input, &AskTo::Person), &sum(tool, &input)),
                expected,
                "{tool} {json}"
            );
        }
    }

    #[test]
    fn a_command_is_named_by_what_it_is_for_or_else_by_its_first_line() {
        let described = input(r#"{"command": "cargo test\n", "description": "Run the tests"}"#);
        let row = super::row("bash", &described, &AskTo::Person);
        assert_eq!((row.title.as_str(), row.mono), ("Run the tests", false));
        assert_eq!(
            doing("bash", &row, &sum("bash", &described)),
            "Run the tests"
        );
        let bare = input(r#"{"command": "\ncargo test --locked\nls"}"#);
        let row = super::row("bash", &bare, &AskTo::Person);
        assert_eq!(
            (row.title.as_str(), row.mono),
            ("cargo test --locked", true)
        );
    }

    #[test]
    fn a_tools_kind_can_turn_on_what_it_is_asked() {
        assert_eq!(kind("work", &input(r#"{"action": "run"}"#)), Kind::Workers);
        assert_eq!(
            kind("work", &input(r#"{"action": "settle"}"#)),
            Kind::Housekeeping
        );
        assert_eq!(kind("aft_safety", &input(r#"{"op": "undo"}"#)), Kind::Edits);
        assert_eq!(
            kind("aft_safety", &input(r#"{"op": "list"}"#)),
            Kind::Housekeeping
        );
        assert_eq!(kind("a_new_tool", &Input::new()), Kind::Other);
    }

    /// The stable id each kind has in the pinned chat-levels JSON, from
    /// the variants there: the Shell kind takes the id of the words the
    /// panel shows for it ("Commands"), the rest lowercase their variant.
    /// Kept next to the table so a new kind fails to compile here until
    /// its id is named.
    fn kind_id(kind: Kind) -> &'static str {
        match kind {
            Kind::Thinking => "thinking",
            Kind::Commentary => "commentary",
            Kind::Shell => "commands",
            Kind::Edits => "edits",
            Kind::Reads => "reads",
            Kind::Workers => "workers",
            Kind::Sent => "sent",
            Kind::Arrivals => "arrivals",
            Kind::Rides => "rides",
            Kind::Housekeeping => "housekeeping",
            Kind::Other => "other",
        }
    }

    /// The tool table as the pinned JSON holds it: its rules in order,
    /// each with its input condition or null, and the kind a call takes
    /// when no rule matches.
    fn export_tool_kinds() -> String {
        let rules: Vec<serde_json::Value> = KIND_RULES
            .iter()
            .map(|rule| {
                serde_json::json!({
                    "tool": rule.tool,
                    "when": rule.when.as_ref().map(|when| serde_json::json!({
                        "field": when.field,
                        "any_of": when.any_of,
                    })),
                    "kind": kind_id(rule.kind),
                })
            })
            .collect();
        let mut text = serde_json::to_string_pretty(&serde_json::json!({
            "rules": rules,
            "fallback": "other",
        }))
        .expect("the tool table serialises to JSON");
        text.push('\n');
        text
    }

    // The phone app pins a copy of the tool table
    // (`fixtures/chat-levels-v1/tool-kinds.json`) and sorts its own calls
    // with it, so this test keeps the checked-in JSON equal to the table,
    // byte for byte. With `REGENERATE_CHAT_LEVELS=1` the test writes the
    // JSON instead; running the core chat-levels test with the same
    // variable set then refreshes the fixture's manifest over every file
    // there.
    #[test]
    fn exported_tool_kinds_match_the_pinned_json() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/chat-levels-v1");
        let text = export_tool_kinds();
        if std::env::var("REGENERATE_CHAT_LEVELS").is_ok() {
            std::fs::write(dir.join("tool-kinds.json"), &text).expect("the JSON writes");
            return;
        }
        let pinned =
            std::fs::read_to_string(dir.join("tool-kinds.json")).expect("the pinned JSON reads");
        assert_eq!(
            pinned, text,
            "tool-kinds.json differs from the tool table; regenerate it with REGENERATE_CHAT_LEVELS=1"
        );
        // Every kind id the table names must be one the pinned levels know.
        let levels =
            std::fs::read_to_string(dir.join("chat-levels.json")).expect("the pinned levels read");
        let levels: serde_json::Value =
            serde_json::from_str(&levels).expect("the pinned levels parse");
        let known: Vec<&str> = levels["kinds"]
            .as_array()
            .expect("the pinned levels hold kinds")
            .iter()
            .map(|kind| kind["id"].as_str().expect("every kind has an id"))
            .collect();
        for rule in KIND_RULES {
            assert!(
                known.contains(&kind_id(rule.kind)),
                "{} names an unknown kind id",
                rule.tool
            );
        }
        assert!(
            known.contains(&"other"),
            "the pinned levels know the fallback"
        );
    }

    #[test]
    fn a_resumed_web_search_is_called_web_search_and_any_other_by_its_query() {
        for (input, title) in [
            (r#"{"resume_id":"rsm_sample"}"#, "Web search"),
            (r#"{"query":"library hours"}"#, "library hours"),
            (
                r#"{"resume_id":"rsm_sample","query":"library hours"}"#,
                "library hours",
            ),
        ] {
            let row = row("web_search", &self::input(input), &AskTo::Person);
            assert_eq!(row.title, title, "{input}");
            assert_eq!(row.icon, Sign::Globe, "{input}");
            assert!(!row.mono && row.subtitle.is_empty(), "{input}");
        }
    }

    #[test]
    fn an_unknown_tool_shows_by_its_name() {
        let given = input(r#"{"count": 3, "about": "the first words\nand more"}"#);
        let row = row("a_new_tool", &given, &AskTo::Person);
        assert_eq!(row.title, "a_new_tool");
        assert_eq!(row.subtitle, "the first words");
        let sum = sum("a_new_tool", &given);
        assert_eq!(sum.verb, "Called a_new_tool");
        assert_eq!(doing("a_new_tool", &row, &sum), "Calling a_new_tool");
    }

    #[test]
    fn a_patch_reads_like_an_edit_of_its_files() {
        let one = input(
            r#"{"patchText": "*** Begin Patch\n*** Update File: src/sample.txt\n@@\n-an old example\n+a new example\n*** End Patch"}"#,
        );
        let row = row("patch", &one, &AskTo::Person);
        assert_eq!(
            (row.title.as_str(), row.subtitle.as_str()),
            ("sample.txt", "src")
        );
        assert_eq!(kind("patch", &one), Kind::Edits);
        let two = input(
            r#"{"patchText": "*** Begin Patch\n*** Update File: src/app/one.rs\n@@\n-a\n+b\n*** Add File: src/app/two.rs\n+c\n*** Update File: src/app/one.rs\n@@\n-d\n+e\n*** End Patch"}"#,
        );
        let row = super::row("patch", &two, &AskTo::Person);
        assert_eq!(
            (row.title.as_str(), row.subtitle.as_str()),
            ("2 files", "src/app")
        );
        let apart = input(
            r#"{"input": "*** Begin Patch\n*** Delete File: docs/a.md\n*** Update File: src/b.rs\n@@\n-x\n+y\n*** End Patch"}"#,
        );
        let row = super::row("apply_patch", &apart, &AskTo::Person);
        assert_eq!((row.title.as_str(), row.subtitle.as_str()), ("2 files", ""));
        let unread = super::row(
            "patch",
            &input(r#"{"patchText": "not a patch"}"#),
            &AskTo::Person,
        );
        assert_eq!(unread.title, "Patch");
    }

    #[test]
    fn a_list_of_outputs_is_counted() {
        assert_eq!(named("3-5,8,12-15"), 8);
        assert_eq!(named(""), 0);
        let row = row("ctx_reduce", &input(r#"{"drop": "1,2,9"}"#), &AskTo::Person);
        assert_eq!(
            row.trailing,
            Some(Trailing::Text(Note::new("3 outputs", Tone::Muted)))
        );
    }

    #[test]
    fn earlier_calls_and_the_current_tool_names_keep_the_same_chat_controls() {
        let fields = input(r#"{"target":"src/one.rs","query":"wind","repo":"weather/guide"}"#);
        for (old, new) in [
            ("aft_search", "search"),
            ("aft_outline", "outline"),
            ("aft_zoom", "zoom"),
            ("aft_inspect", "inspect"),
            ("aft_callgraph", "callgraph"),
            ("aft_conflicts", "conflicts"),
            ("aft_delete", "delete"),
            ("aft_move", "move"),
            ("aft_safety", "safety"),
            ("ast_grep_search", "ast_search"),
            ("ast_grep_replace", "ast_replace"),
            ("code_search", "github_code_search"),
        ] {
            assert_eq!(kind(new, &fields), kind(old, &fields), "{new}");
            assert_ne!(kind(new, &fields), Kind::Other, "{new}");
        }
        assert_eq!(kind("safety", &input(r#"{"op":"restore"}"#)), Kind::Edits);
        assert_eq!(kind("safety", &fields), Kind::Housekeeping);
        for name in ["search", "github_code_search", "aft_search", "code_search"] {
            assert_eq!(row(name, &fields, &AskTo::Person).title, "wind");
            assert_eq!(sum(name, &fields).key, "search");
        }
        assert_eq!(
            row("github_code_search", &fields, &AskTo::Person).subtitle,
            "weather/guide"
        );
        assert_eq!(row("outline", &fields, &AskTo::Person).title, "one.rs");
        assert_eq!(
            file_path("outline", &fields, &[]).as_deref(),
            Some("src/one.rs")
        );
        assert!(file_path("outline", &fields, &["/target".into()]).is_none());
    }
}
