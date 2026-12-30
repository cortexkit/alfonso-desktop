//! File addresses on a tool page are text from a call, not trusted links.

use std::{
    collections::BTreeSet,
    path::{Component, Path, PathBuf},
};

use serde_json::Value;

use crate::panes::details_dialog::folders::remote::absolute;

pub use super::aft::read_answer::{ReadAnswer, read as numbered_read};

/// A checked root (if known) for a call that ran on this computer.
pub struct LocalFiles<'a> {
    root: Option<&'a str>,
    detail: &'a Value,
    record: &'a Value,
    legacy: bool,
}

impl<'a> LocalFiles<'a> {
    pub fn from_call(
        detail: &'a Value,
        record: &'a Value,
        computer_here: Option<&str>,
        legacy_here: bool,
        legacy_root: Option<&'a str>,
    ) -> Option<Self> {
        let root = detail.get("root").or_else(|| record.get("root"));
        let machine = detail
            .get("root_computer")
            .or_else(|| record.get("root_computer"));
        if root.is_none() && machine.is_none() {
            return legacy_here.then_some(Self {
                root: legacy_root,
                detail,
                record,
                legacy: true,
            });
        }
        // A newer publication without a computer id is not evidence that the file is here.
        let here = computer_here.filter(|id| !id.is_empty())?;
        if machine.and_then(Value::as_str) != Some(here) {
            return None;
        }
        Some(Self {
            root: root.and_then(Value::as_str),
            detail,
            record,
            legacy: false,
        })
    }

    pub fn resolve(&self, raw: &str) -> Option<PathBuf> {
        let path = Path::new(raw);
        if !valid_spelling(raw) || path.file_name().is_none() {
            return None;
        }
        if absolute(raw) {
            return native_absolute(raw).map(Path::to_path_buf);
        }
        if path.has_root() || raw.starts_with('~') {
            return None;
        }
        let mut relative = PathBuf::new();
        for component in path.components() {
            match component {
                Component::Normal(name) => {
                    relative.push(name);
                }
                Component::ParentDir if relative.pop() => {}
                Component::CurDir => {}
                _ => return None,
            }
        }
        relative.file_name()?;
        if let Some(known) =
            absolute_for(self.detail, raw).or_else(|| absolute_for(self.record, raw))
        {
            return native_absolute(known)
                .filter(|path| path.file_name().is_some())
                .map(Path::to_path_buf);
        }
        Some(native_absolute(self.root?)?.join(relative))
    }

    pub fn single_path(&self) -> Option<&'a str> {
        if items(self.detail, "files").len() > 1
            || self
                .record
                .get("fileCount")
                .and_then(Value::as_u64)
                .is_some_and(|count| count > 1)
        {
            return None;
        }
        [self.detail, self.record]
            .into_iter()
            .find_map(|publication| {
                if items(publication, "files").len() > 1 {
                    return None;
                }
                if let Some(path) = publication.get("path").and_then(Value::as_str) {
                    return Some(path);
                }
                if let [file] = items(publication, "files") {
                    return file.get("path")?.as_str();
                }
                let path = publication.get("absolutePath")?.as_str()?;
                absolute(path).then_some(path)
            })
    }

    pub fn deleted(&self, raw: &str) -> bool {
        [self.detail, self.record].into_iter().any(|publication| {
            items(publication, "files").iter().any(|file| {
                file.get("path").and_then(Value::as_str) == Some(raw)
                    && file.get("change").and_then(Value::as_str) == Some("deleted")
            })
        })
    }

    pub fn grep_lines(&self, raw: &str) -> GrepLines {
        let cut = items(self.detail, "files")
            .iter()
            .filter(|file| {
                file.get("path").and_then(Value::as_str) == Some(raw)
                    || file.get("absolutePath").and_then(Value::as_str) == Some(raw)
            })
            .flat_map(|file| items(file, "hits"))
            .filter_map(|hit| {
                (hit.get("cut").and_then(Value::as_bool) == Some(true)).then_some(())?;
                hit.get("line")?.as_u64()
            })
            .collect();
        GrepLines {
            cut,
            legacy: self.legacy,
        }
    }
}

pub struct GrepLines {
    cut: BTreeSet<u64>,
    legacy: bool,
}

impl GrepLines {
    /// Only a whole grep line is evidence that the file's line has changed.
    pub fn complete<'text>(
        &self,
        line: Option<u64>,
        text: &'text str,
        cut: bool,
    ) -> Option<&'text str> {
        let line = line?;
        let old_cut = self.legacy
            && (text.chars().nth(479).is_some() || text.starts_with('…') || text.ends_with('…'));
        (!cut && !self.cut.contains(&line) && !old_cut).then_some(text)
    }
}

fn items<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn absolute_for<'a>(publication: &'a Value, raw: &str) -> Option<&'a str> {
    let path = |value: &'a Value| {
        (value.get("path")?.as_str()? == raw).then_some(())?;
        value.get("absolutePath")?.as_str()
    };
    path(publication)
        .or_else(|| items(publication, "files").iter().find_map(path))
        .or_else(|| {
            items(publication, "targets")
                .iter()
                .flat_map(|target| items(target, "files"))
                .find_map(path)
        })
}

fn native_absolute(raw: &str) -> Option<&Path> {
    let path = Path::new(raw);
    (valid_spelling(raw) && absolute(raw) && path.is_absolute()).then_some(path)
}

fn valid_spelling(raw: &str) -> bool {
    // Apart from an absolute Windows drive prefix, a colon can mean a URL
    // scheme, a drive-relative path, or a Windows alternate data stream.
    let suffix = raw
        .get(2..)
        .filter(|_| cfg!(windows) && !raw.starts_with('/') && absolute(raw))
        .unwrap_or(raw);
    !raw.is_empty()
        && !raw.chars().any(char::is_control)
        && !["//", "\\\\", "/\\", "\\/"]
            .iter()
            .any(|prefix| raw.starts_with(prefix))
        && if cfg!(windows) {
            !suffix.contains(':')
        } else {
            !has_scheme(raw)
        }
        && (cfg!(windows) || !raw.contains('\\'))
        && (!cfg!(windows)
            || suffix
                .split(['/', '\\'])
                .all(|part| part == "." || part == ".." || !part.ends_with(['.', ' '])))
}

fn has_scheme(raw: &str) -> bool {
    raw.split_once(':').is_some_and(|(scheme, _)| {
        let mut bytes = scheme.bytes();
        bytes.next().is_some_and(|ch| ch.is_ascii_alphabetic())
            && bytes.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'+' | b'-' | b'.'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const HERE: &str = "0123456789abcdef0123456789abcdef";
    const ROOT: &str = if cfg!(windows) {
        "C:/project"
    } else {
        "/project"
    };

    #[test]
    fn call_file_paths_require_a_known_computer_and_stay_under_the_root() {
        let detail = json!({"root": ROOT, "root_computer": HERE});
        let local = LocalFiles::from_call(&detail, &Value::Null, Some(HERE), false, None).unwrap();
        assert_eq!(
            local.resolve("src/../main.rs"),
            Some(Path::new(ROOT).join("main.rs"))
        );
        for raw in [
            "../../file",
            "src/../../file",
            "..",
            "//host/share/file",
            "\\\\host\\share\\file",
            "/\\host/share",
            "smb://example.org/share",
            "https:example.com/file",
            "c:file",
        ] {
            assert_eq!(local.resolve(raw), None, "{raw}");
        }
        assert!(
            LocalFiles::from_call(&detail, &Value::Null, Some("other"), true, Some(ROOT)).is_none()
        );
        assert!(LocalFiles::from_call(&detail, &Value::Null, None, true, Some(ROOT)).is_none());
        let unknown = json!({"root": ROOT});
        assert!(
            LocalFiles::from_call(&unknown, &Value::Null, Some(HERE), true, Some(ROOT)).is_none()
        );
        assert!(
            LocalFiles::from_call(&Value::Null, &Value::Null, Some(HERE), false, Some(ROOT))
                .is_none()
        );
        let legacy =
            LocalFiles::from_call(&Value::Null, &Value::Null, None, true, Some(ROOT)).unwrap();
        assert_eq!(
            legacy.resolve("src/main.rs"),
            Some(Path::new(ROOT).join("src").join("main.rs"))
        );
    }

    #[test]
    fn call_file_detail_precedes_the_record_for_computer_root_and_absolute_name() {
        let detailed = format!("{ROOT}/full.rs");
        let summary = format!("{ROOT}/short.rs");
        let detail = json!({"root": ROOT, "root_computer": HERE, "files":[{"path":"file.rs", "absolutePath":detailed}]});
        let record = json!({"root": "wrong", "root_computer": "wrong", "path":"file.rs", "absolutePath":summary});
        let local = LocalFiles::from_call(&detail, &record, Some(HERE), false, None).unwrap();
        assert_eq!(local.resolve("file.rs"), Some(PathBuf::from(&detailed)));
        assert_eq!(
            local.resolve("local.rs"),
            Some(Path::new(ROOT).join("local.rs"))
        );
        let record =
            json!({"root": ROOT, "root_computer": HERE, "path":"file.rs", "absolutePath":summary});
        let local = LocalFiles::from_call(&Value::Null, &record, Some(HERE), false, None).unwrap();
        assert_eq!(local.resolve("file.rs"), Some(PathBuf::from(summary)));
    }

    #[cfg(unix)]
    #[test]
    fn call_file_accepts_native_punctuation_without_following_a_scheme() {
        let detail = json!({"root": ROOT, "root_computer": HERE});
        let local = LocalFiles::from_call(&detail, &Value::Null, Some(HERE), false, None).unwrap();
        let file = "/sample/shared/field note # %:copy.txt";
        assert_eq!(local.resolve(file), Some(PathBuf::from(file)));
        assert_eq!(local.resolve("http:file"), None);
    }

    #[test]
    fn call_file_compares_complete_grep_lines_but_not_cut_lines() {
        let detail = json!({"root":ROOT,"root_computer":HERE,"files":[{"path":"file.rs", "hits":[{"line":55,"cut":true}]}]});
        let modern = LocalFiles::from_call(&detail, &Value::Null, Some(HERE), false, None).unwrap();
        let modern = modern.grep_lines("file.rs");
        let long = "x".repeat(480);
        assert_eq!(
            modern.complete(Some(55), "beginning of a line", false),
            None
        );
        assert_eq!(
            modern.complete(Some(56), "cut only on the page", true),
            None
        );
        assert_eq!(modern.complete(Some(57), &long, false), Some(long.as_str()));
        let old =
            LocalFiles::from_call(&Value::Null, &Value::Null, None, true, Some(ROOT)).unwrap();
        let old = old.grep_lines("file.rs");
        for cut in [long.as_str(), "… partial line", "partial line …"] {
            assert_eq!(old.complete(Some(57), cut, false), None);
        }
        assert_eq!(
            old.complete(Some(57), &long[..479], false),
            Some(&long[..479])
        );
    }
}
