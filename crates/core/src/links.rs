//! Where a link in an agent's text leads, including paths beside a document.

use crate::model::{Model, Work};

pub const WORK_NOT_STARTED: &str = "This work hasn’t started yet.";

/// A session kept for accounting is evidence that the worker ran, not
/// that its transcript can be opened.
pub fn work_unavailable(item: &Work) -> &'static str {
    if item.executions.is_empty() {
        WORK_NOT_STARTED
    } else {
        crate::step_log::NO_SESSION
    }
}

/// The work dialog a link names, or the reason it cannot be opened.
pub enum WorkLink<'a> {
    /// A row in the work the app has read.
    Open {
        /// The Alfonso who delegated the work.
        agent: &'a str,
        /// The row that opens the same dialog in Delegated work.
        item: &'a Work,
    },
    /// The words to show in place of opening a dialog.
    Unavailable(&'static str),
    /// No loaded row names the work. A press can ask Prefrontal for it.
    Missing,
}

/// Looks for a link's work in the delegated work the app has already read.
///
/// The app knows only the work its Delegated work panes list, which for each
/// Alfonso is the work running now and its newest page, so an older work id
/// may not be found. Work that has run in no session yet, such as a mason
/// still waiting to start, has no dialog to open.
pub fn work_link<'a>(model: Option<&'a Model>, id: &str) -> WorkLink<'a> {
    let found = model.and_then(|model| {
        model.work.iter().find_map(|(agent, items)| {
            let item = items.iter().find(|work| work.id == id)?;
            Some((agent, item))
        })
    });
    listed_work(found.map(|(agent, item)| (agent.as_str(), item)))
}

/// Finds the work row whose execution reported into this Alfonso's chat.
/// A partial match or an ambiguous match must not open a row.
pub fn work_execution_link<'a>(model: Option<&'a Model>, agent: &str, task: &str) -> WorkLink<'a> {
    let Some((agent, rows)) = model
        .filter(|_| !task.is_empty())
        .and_then(|model| model.work.get_key_value(agent))
    else {
        return listed_work(None);
    };
    let mut exact = rows
        .iter()
        .filter(|row| {
            row.executions
                .iter()
                .any(|execution| execution.execution_id.as_deref() == Some(task))
        })
        .peekable();
    if exact.peek().is_some() {
        return unique_work(agent, exact);
    }

    // Remove raw-session matching once every Prefrontal sends execution ids.
    // Older rows can spell the whole task id with or without `session-`.
    let named = format!("session-{task}");
    unique_work(
        agent,
        rows.iter().filter(|row| {
            row.executions
                .iter()
                .all(|execution| execution.execution_id.is_none())
                && row.executions.iter().any(|execution| {
                    execution
                        .raw_session
                        .as_deref()
                        .is_some_and(|raw| raw == task || raw == named)
                })
        }),
    )
}

fn unique_work<'a>(agent: &'a str, mut found: impl Iterator<Item = &'a Work>) -> WorkLink<'a> {
    match (found.next(), found.next()) {
        (Some(row), None) => listed_work(Some((agent, row))),
        (Some(_), Some(_)) => {
            WorkLink::Unavailable("More than one listed work item matches this report.")
        }
        _ => listed_work(None),
    }
}

fn listed_work<'a>(found: Option<(&'a str, &'a Work)>) -> WorkLink<'a> {
    match found {
        Some((_, item)) if item.run.is_none() && item.tasks().is_empty() => {
            WorkLink::Unavailable(work_unavailable(item))
        }
        Some((agent, item)) => WorkLink::Open { agent, item },
        None => WorkLink::Missing,
    }
}

/// Where a link leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A web page, by its address.
    Web(String),
    /// An ask, by its request id.
    Ask(String),
    /// An artifact, by its id.
    Artifact(String),
    /// A piece of delegated work, by Prefrontal's work item id.
    Work(String),
    /// An absolute path on this computer, at `line` (from 1) when the link
    /// names one. The reader uses the reply to tell a file from a folder.
    File {
        /// The absolute path on this computer.
        path: String,
        /// The first line the link names, counted from one.
        line: Option<u32>,
        /// The last line of an explicit range, inclusive.
        last_line: Option<u32>,
    },
    /// Anything the app has nowhere to open.
    Other,
}

/// Whether `text` is `prefix` followed by at least eight lower-case hex
/// digits and nothing else, as ask and artifact ids are.
fn is_id(text: &str, prefix: &str) -> bool {
    text.strip_prefix(prefix).is_some_and(|rest| {
        rest.len() >= 8
            && rest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// Whether `text` starts with a Windows drive, such as `C:\` or `C:/`.
fn drive(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

/// The scheme `text` starts with, as a URL's: a letter, then letters, digits,
/// `+`, `-` or `.`, then a colon.
fn scheme(text: &str) -> Option<&str> {
    let (scheme, _) = text.split_once(':')?;
    let mut bytes = scheme.bytes();
    let first = bytes.next()?;
    (first.is_ascii_alphabetic()
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')))
    .then_some(scheme)
}

/// Where the link with address `href` leads.
pub fn target(href: &str) -> Target {
    let href = href.trim();
    if !drive(href)
        && let Some(scheme) = scheme(href)
    {
        return match scheme.to_ascii_lowercase().as_str() {
            "http" | "https" => Target::Web(href.to_string()),
            _ => Target::Other,
        };
    }
    if is_id(href, "ask_") {
        return Target::Ask(href.to_string());
    }
    if is_id(href, "art_") {
        return Target::Artifact(href.to_string());
    }
    if is_id(href, "wi_") {
        return Target::Work(href.to_string());
    }
    let Ok(path) = percent_encoding::percent_decode_str(href).decode_utf8() else {
        return Target::Other;
    };
    if !(path.starts_with('/') || drive(&path)) {
        return Target::Other;
    }
    file_at(&path)
}

/// A trailing separator explicitly names a folder, even if it is gone or
/// cannot be read. A backslash is only a separator on a Windows path.
pub fn explicit_folder(path: &str) -> bool {
    path.ends_with('/') || drive(path) && path.ends_with('\\')
}

/// Remove a folder's trailing separators without changing a filesystem root.
pub fn folder_path(path: &str) -> &str {
    let trimmed = if drive(path) {
        path.trim_end_matches(['/', '\\'])
    } else {
        path.trim_end_matches('/')
    };
    if trimmed.is_empty() || drive(path) && trimmed.len() == 2 {
        path
    } else {
        trimmed
    }
}

/// Join a name from a listing without allowing it to introduce a path step.
pub fn folder_child(folder: &str, name: &str) -> Option<String> {
    let windows = drive(folder);
    if matches!(name, "" | "." | "..")
        || name.contains('/')
        || windows && name.contains(['\\', ':'])
    {
        return None;
    }
    let separator = if explicit_folder(folder) {
        ""
    } else if windows {
        "\\"
    } else {
        "/"
    };
    Some(format!("{folder}{separator}{name}"))
}

/// The file `path` names, at the line its end names, if any: `main.rs:12`
/// names line 12, `main.rs:12:4` a column too (unused), and `notes.md:12-14`
/// an inclusive range. Zero and reversed ranges name no line.
fn file_at(path: &str) -> Target {
    let number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let (path, line, last_line) = match path.rsplit_once(':') {
        Some((rest, last)) if number(last) => match rest.rsplit_once(':') {
            Some((file, line)) if number(line) => (file, line.parse().ok(), None),
            _ => (rest, last.parse().ok(), None),
        },
        Some((rest, suffix)) => match suffix.split_once('-') {
            Some((first, last)) if number(first) && number(last) => {
                match (first.parse::<u32>(), last.parse::<u32>()) {
                    (Ok(first), Ok(last)) if first > 0 && last >= first => {
                        (rest, Some(first), Some(last))
                    }
                    _ => (rest, None, None),
                }
            }
            _ => (path, None, None),
        },
        _ => (path, None, None),
    };
    Target::File {
        path: path.to_owned(),
        line: line.filter(|line: &u32| *line > 0),
        last_line,
    }
}

/// Whether `href` is a relative path: not an address, an id or an absolute
/// path, and not a `#part` of the document itself.
pub fn relative(href: &str) -> bool {
    let href = href.trim();
    !href.is_empty()
        && !href.starts_with('#')
        && target(href) == Target::Other
        && scheme(href).is_none()
}

/// The file the relative link `href` names, taken from `folder`, the absolute
/// folder its document sits in: `.` and `..` steps applied, never above the
/// folder's root or drive, and any `#part` or `?query` left off. `None` for a
/// link that isn't a relative path, or a folder that isn't absolute.
pub fn beside(href: &str, folder: &str) -> Option<Target> {
    if !relative(href) {
        return None;
    }
    let href = href.trim().split(['#', '?']).next().unwrap_or_default();
    let href = percent_encoding::percent_decode_str(href)
        .decode_utf8()
        .ok()?;
    let windows = drive(folder);
    if !(windows || folder.starts_with('/')) {
        return None;
    }
    let mut parts: Vec<&str> = folder
        .split(['/', '\\'])
        .filter(|p| !p.is_empty())
        .collect();
    // On Windows the drive is the first part, and `..` never takes it off.
    let floor = usize::from(windows);
    for step in href.split(['/', '\\']) {
        match step {
            "" | "." => {}
            ".." => {
                if parts.len() > floor {
                    parts.pop();
                }
            }
            step => parts.push(step),
        }
    }
    let folder_link = href.ends_with('/') || windows && href.ends_with('\\');
    let mut path = if windows {
        parts.join("\\")
    } else {
        format!("/{}", parts.join("/"))
    };
    if (folder_link || windows && parts.len() == 1) && !explicit_folder(&path) {
        path.push(if windows { '\\' } else { '/' });
    }
    Some(file_at(&path))
}

/// The path `text` names, as the person selected it in a document: without
/// what usually wraps a path written in prose (backticks, quotes, brackets)
/// or ends a sentence after it. `None` unless it looks like a path: no space
/// or line break, and a folder separator or a file extension of two to eight
/// letters or digits, so a selected word or "e.g." offers nothing.
pub fn named_path(text: &str) -> Option<String> {
    let wraps = |c: char| matches!(c, '`' | '"' | '\'' | '(' | ')' | '<' | '>' | '[' | ']');
    let text = text
        .trim()
        .trim_start_matches(wraps)
        .trim_end_matches(|c| wraps(c) || matches!(c, '.' | ',' | ';' | ':' | '!' | '?'));
    if text.is_empty() || text.len() > 1024 || text.chars().any(char::is_whitespace) {
        return None;
    }
    let name = text.rsplit(['/', '\\']).next().unwrap_or(text);
    let name = name.split(':').next().unwrap_or(name);
    let extension = name.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty()
            && (2..=8).contains(&extension.len())
            && extension.bytes().all(|b| b.is_ascii_alphanumeric())
    });
    (text.contains(['/', '\\']) || extension).then(|| text.to_string())
}

/// A local file named by the selected text in a document.
#[derive(Debug, PartialEq, Eq)]
pub struct SelectedFile {
    pub path: String,
    pub line: Option<u32>,
    pub last_line: Option<u32>,
}

impl SelectedFile {
    /// The document menu names the file without its folders.
    pub fn label(&self) -> String {
        let name = self.path.rsplit(['/', '\\']).next().unwrap_or(&self.path);
        format!("Open {name}")
    }
}

/// What the whole selection names: an absolute path as it is, `~/` or `~\`
/// from the person's home, or a relative path from the document's folder.
/// Words that don't look like a path, addresses, and relative paths with no
/// known folder offer no file to open.
pub fn selected_file(text: &str, folder: Option<&str>) -> Option<SelectedFile> {
    let path = named_path(text)?;
    let target = if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        let home = dirs::home_dir()?;
        beside(rest, home.to_str()?)?
    } else {
        match target(&path) {
            Target::Other => beside(&path, folder?)?,
            target => target,
        }
    };
    match target {
        Target::File {
            path,
            line,
            last_line,
        } => Some(SelectedFile {
            path,
            line,
            last_line,
        }),
        _ => None,
    }
}

/// The folder a file sits in, for resolving links relative to that file.
pub fn containing_folder(path: &str) -> Option<String> {
    path.rsplit_once(['/', '\\'])
        .map(|(folder, _)| if folder.is_empty() { "/" } else { folder }.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn register_native(rows: &mut [Work]) {
        let row = rows
            .iter_mut()
            .find(|work| work.id == "wi_bg_native")
            .unwrap();
        assert!(
            row.session.is_none(),
            "the recording has no registration receipt"
        );
        row.session = Some(crate::wire::context::SessionRef {
            runner: "opencode".into(),
            harness: "opencode".into(),
            session: "session-bg_native".into(),
        });
    }

    #[test]
    fn work_execution_links_match_whole_sessions_in_the_chat_owners_work_only() {
        let sample: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/agent-details-v1/broca-work.json"
        ))
        .unwrap();
        let (details, unreadable) =
            crate::wire::details::details(sample["reply"].to_string().as_bytes()).unwrap();
        assert!(unreadable.is_empty());
        let mut model = Model::sample(0);
        model.work.insert("owner".into(), details.work);
        assert!(matches!(
            work_execution_link(Some(&model), "owner", "bg_native"),
            WorkLink::Unavailable(crate::step_log::NO_SESSION)
        ));
        register_native(model.work.get_mut("owner").unwrap());
        for task in ["bg_broca_first", "bg_broca", "bg_native"] {
            let WorkLink::Open { agent, item } = work_execution_link(Some(&model), "owner", task)
            else {
                panic!("{task} did not find its listed work");
            };
            assert_eq!(agent, "owner");
            assert_eq!(
                item.id,
                if task == "bg_native" {
                    "wi_bg_native"
                } else {
                    "wi_bg_broca"
                }
            );
        }
        assert!(matches!(
            work_execution_link(Some(&model), "owner", "bg_broca_firs"),
            WorkLink::Missing
        ));
        assert!(matches!(
            work_execution_link(Some(&model), "another", "bg_broca_first"),
            WorkLink::Missing
        ));

        let rows = model.work.get_mut("owner").unwrap();
        let mut duplicate = rows
            .iter()
            .find(|row| row.id == "wi_bg_broca")
            .unwrap()
            .clone();
        duplicate.id = "wi_duplicate".into();
        rows.push(duplicate);
        assert!(matches!(
            work_execution_link(Some(&model), "owner", "bg_broca_first"),
            WorkLink::Unavailable("More than one listed work item matches this report.")
        ));
    }

    #[test]
    fn work_execution_link_uses_the_execution_id_even_with_an_unrelated_raw_session() {
        let sample: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/agent-details-v2/broca-work.json"
        ))
        .unwrap();
        let (mut details, unreadable) =
            crate::wire::details::details(sample["reply"].to_string().as_bytes()).unwrap();
        assert!(unreadable.is_empty());
        register_native(&mut details.work);
        let row = details
            .work
            .iter_mut()
            .find(|row| row.id == "wi_bg_native")
            .unwrap();
        row.executions[0].raw_session = Some("session-not-a-task-id".into());
        let mut legacy = row.clone();
        legacy.id = "wi_legacy".into();
        legacy.executions[0].execution_id = None;
        legacy.executions[0].raw_session = Some("bg_native".into());

        let mut model = Model::sample(0);
        model.work.insert("owner".into(), details.work);
        let find = |model: &Model, id: &str| match work_execution_link(Some(model), "owner", id) {
            WorkLink::Open { item, .. } => Some(item.id.clone()),
            _ => None,
        };
        assert_eq!(
            find(&model, "bg_native").as_deref(),
            Some("wi_bg_native"),
            "the card must open its execution's row even when the raw session is unrelated"
        );
        assert_eq!(find(&model, "bg_nativ"), None);
        assert_eq!(find(&model, "session-not-a-task-id"), None);

        model.work.get_mut("owner").unwrap().push(legacy);
        assert_eq!(find(&model, "bg_native").as_deref(), Some("wi_bg_native"));
        let rows = model.work.get_mut("owner").unwrap();
        let mut duplicate = rows
            .iter()
            .find(|row| row.id == "wi_bg_native")
            .unwrap()
            .clone();
        duplicate.id = "wi_duplicate".into();
        rows.push(duplicate);
        assert!(matches!(
            work_execution_link(Some(&model), "owner", "bg_native"),
            WorkLink::Unavailable("More than one listed work item matches this report.")
        ));
    }

    fn file(path: &str, line: Option<u32>) -> Target {
        Target::File {
            path: path.into(),
            line,
            last_line: None,
        }
    }

    #[test]
    fn link_line_ranges_are_inclusive_and_invalid_ranges_name_no_line() {
        assert_eq!(
            beside("./report.md:3714-3720", "/Work"),
            Some(Target::File {
                path: "/Work/report.md".into(),
                line: Some(3714),
                last_line: Some(3720),
            })
        );
        assert_eq!(
            target("C:/Work/report.md:7-7"),
            Target::File {
                path: "C:/Work/report.md".into(),
                line: Some(7),
                last_line: Some(7),
            }
        );
        for suffix in ["3-2", "0-3", "0-0", "3-0", "3-4294967296"] {
            assert_eq!(
                target(&format!("/Work/report.md:{suffix}")),
                file("/Work/report.md", None)
            );
        }
        assert_eq!(
            target("/Work/report.md:draft-revision"),
            file("/Work/report.md:draft-revision", None)
        );
    }

    #[test]
    fn each_link_leads_where_the_iphone_app_sends_it() {
        assert_eq!(
            target("https://example.org/a?b=1"),
            Target::Web("https://example.org/a?b=1".into())
        );
        assert_eq!(
            target("HTTP://example.org"),
            Target::Web("HTTP://example.org".into())
        );
        assert_eq!(
            target("ask_0123456789abcdef"),
            Target::Ask("ask_0123456789abcdef".into())
        );
        assert_eq!(
            target("art_12ab34cd"),
            Target::Artifact("art_12ab34cd".into())
        );
        assert_eq!(
            target("wi_0123456789abcdef"),
            Target::Work("wi_0123456789abcdef".into())
        );
        assert_eq!(
            target("/Users/ada/main.rs"),
            file("/Users/ada/main.rs", None)
        );
        assert_eq!(
            target("/Users/ada/main.rs:12"),
            file("/Users/ada/main.rs", Some(12))
        );
        assert_eq!(
            target("/Users/ada/main.rs:12:4"),
            file("/Users/ada/main.rs", Some(12))
        );
        assert_eq!(
            target("/Users/ada/main.rs:0"),
            file("/Users/ada/main.rs", None)
        );
        assert_eq!(
            target("/Users/ada/My%20Notes.md"),
            file("/Users/ada/My Notes.md", None)
        );
        assert_eq!(
            target("C:\\work\\main.rs:7"),
            file("C:\\work\\main.rs", Some(7))
        );
        assert_eq!(target("C:/work/main.rs"), file("C:/work/main.rs", None));
        // Nowhere to open: an id too short or upper-case, a relative path,
        // or another scheme (including file:).
        for other in [
            "ask_123",
            "ask_0123456789ABCDEF",
            "src/main.rs:12",
            "main.rs:12",
            "file:///Users/ada/a.rs",
            "mailto:a@b.c",
            "",
        ] {
            assert_eq!(target(other), Target::Other, "{other}");
        }
    }

    #[test]
    fn folder_view_paths_keep_explicit_folder_markers() {
        assert_eq!(target("/"), file("/", None));
        assert_eq!(target("C:\\"), file("C:\\", None));
        assert_eq!(
            beside("./notes/", "/work"),
            Some(file("/work/notes/", None))
        );
        assert!(explicit_folder("/work/notes/"));
        assert!(!explicit_folder("/work/notes\\"));
        assert_eq!(folder_path("/work/notes/"), "/work/notes");
        assert_eq!(folder_path("C:\\"), "C:\\");
        assert_eq!(folder_child("C:\\", "notes"), Some("C:\\notes".into()));
        assert_eq!(folder_child("/work", ".."), None);
    }

    /// A relative link in a document names the file beside it, steps up
    /// and down applied, on macOS and Linux paths and Windows ones alike.
    #[test]
    fn a_relative_link_names_the_file_beside_its_document() {
        let folder = "/Users/ada/mc/designs";
        assert_eq!(
            beside("contract.md", folder),
            Some(file("/Users/ada/mc/designs/contract.md", None))
        );
        assert_eq!(
            beside("./profiles-draft/README.md", folder),
            Some(file("/Users/ada/mc/designs/profiles-draft/README.md", None))
        );
        assert_eq!(
            beside("../research/memory%20levels.md#pool", folder),
            Some(file("/Users/ada/mc/research/memory levels.md", None))
        );
        assert_eq!(
            beside("src/main.rs:12", "/Users/ada/repo"),
            Some(file("/Users/ada/repo/src/main.rs", Some(12)))
        );
        // Never above the root or the drive.
        assert_eq!(beside("../../../a.md", "/u"), Some(file("/a.md", None)));
        assert_eq!(
            beside("..\\..\\..\\notes.md", "C:\\work\\docs"),
            Some(file("C:\\notes.md", None))
        );
        assert_eq!(
            beside("../a.md", "C:\\work\\docs"),
            Some(file("C:\\work\\a.md", None))
        );
        // Not relative paths: the document's own part, an address, an id,
        // an absolute path. And a folder that isn't absolute places nothing.
        for other in [
            "#pool",
            "https://example.org/a.md",
            "mailto:a@b.c",
            "art_12ab34cd",
            "/Users/ada/a.md",
            "",
        ] {
            assert_eq!(beside(other, folder), None, "{other}");
        }
        assert_eq!(beside("a.md", "designs"), None);
    }

    #[test]
    fn a_selected_path_names_the_file_to_open() {
        let folder = Some("/Users/ada/mc/designs");
        let pick = |words| selected_file(words, folder);
        let file = |path: &str, line| SelectedFile {
            path: path.into(),
            line,
            last_line: None,
        };
        assert_eq!(
            pick("`../research/memory-levels.md`,"),
            Some(file("/Users/ada/mc/research/memory-levels.md", None))
        );
        assert_eq!(
            pick("mc-memory-profile-v1.md."),
            Some(file("/Users/ada/mc/designs/mc-memory-profile-v1.md", None))
        );
        assert_eq!(
            pick(" /Users/ada/repo/src/main.rs:12 "),
            Some(file("/Users/ada/repo/src/main.rs", Some(12)))
        );
        assert_eq!(
            pick("./notes.md:12"),
            Some(file("/Users/ada/mc/designs/notes.md", Some(12)))
        );
        assert_eq!(
            pick("C:\\work\\notes.md:12").unwrap().label(),
            "Open notes.md"
        );
        let home = dirs::home_dir().unwrap();
        let home = home.to_str().unwrap().trim_end_matches(['/', '\\']);
        let path = pick("~/Work/notes.md").unwrap().path;
        assert!(
            path.starts_with(home) && path.ends_with("notes.md"),
            "{path}"
        );
        for other in [
            "memory",
            "e.g.",
            "two words.md",
            "https://example.org/a.md",
            "art_12ab34cd",
            "notes.md:12", // A bare name before a colon looks like a URL scheme.
            "",
        ] {
            assert_eq!(pick(other), None, "{other}");
        }
        assert_eq!(selected_file("notes.md", None), None);
    }
}
