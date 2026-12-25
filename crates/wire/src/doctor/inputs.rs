//! Inputs for an installed `ck`; the caller owns the process and its pipes.

use std::fmt;

use serde::Serialize;
use zeroize::Zeroizing;

use super::check::{Finding, FixClass, NoSelection};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Windows,
    MacOs,
    Linux,
}

/// `data_home` is LOCALAPPDATA on Windows and XDG_DATA_HOME elsewhere.
/// Construct paths for the requested system, not for the compiler's host.
pub fn ck_candidates(system: System, data_home: Option<&str>, home: Option<&str>) -> Vec<String> {
    let data_home = data_home.filter(|s| !s.is_empty());
    if system == System::Windows {
        let Some(root) = data_home else {
            return Vec::new();
        };
        let root = root.trim_end_matches(['\\', '/']);
        return vec![
            format!(r"{root}\cortexkit\cmd\ck.exe"),
            format!(r"{root}\cortexkit\bin\ck.exe"),
        ];
    }
    let data = match data_home {
        Some(root) => root.trim_end_matches('/').to_owned(),
        None => {
            let Some(home) = home.filter(|s| !s.is_empty()) else {
                return Vec::new();
            };
            format!("{}/.local/share", home.trim_end_matches('/'))
        }
    };
    vec![
        format!("{data}/cortexkit/cmd/ck"),
        format!("{data}/cortexkit/bin/ck"),
    ]
}

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn parent_arg(args: &mut Vec<String>, parent_window: Option<usize>) {
    if let Some(handle) = parent_window {
        args.extend(["--parent-window".into(), handle.to_string()]);
    }
}

pub fn check_args(from: Option<&str>, evidence: bool) -> Vec<String> {
    let mut argv = args(&["doctor", "--json", "--stream"]);
    if let Some(file) = from {
        argv.extend(args(&["--from", file]));
    }
    if evidence {
        argv.push("--evidence".into());
    }
    argv
}

pub fn agent_args(from: Option<&str>, parent_window: Option<usize>) -> Vec<String> {
    let mut argv = args(&["doctor", "--agent", "--stream"]);
    if let Some(file) = from {
        argv.extend(args(&["--from", file]));
    }
    parent_arg(&mut argv, parent_window);
    argv
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FixArgsError {
    EmptySelection,
    DuplicateKey(String),
    NotSelectable { key: String, reason: NoSelection },
}

pub fn fix_args(
    selected: &[&Finding],
    risky_chosen: bool,
    evidence: bool,
    parent_window: Option<usize>,
) -> Result<Vec<String>, FixArgsError> {
    if selected.is_empty() {
        return Err(FixArgsError::EmptySelection);
    }
    let mut keys = std::collections::HashSet::new();
    let mut entries = Vec::with_capacity(selected.len());
    let mut has_risky = false;
    for finding in selected {
        if !keys.insert(&finding.key) {
            return Err(FixArgsError::DuplicateKey(finding.key.clone()));
        }
        let fix = finding
            .selectable_fix()
            .map_err(|reason| FixArgsError::NotSelectable {
                key: finding.key.clone(),
                reason,
            })?;
        has_risky |= fix.class == FixClass::Risky;
        entries.push(format!("{}@{}", finding.key, fix.digest));
    }
    let mut argv = args(&["doctor", "--fix", "--json", "--stream", "--only"]);
    argv.push(entries.join(","));
    if risky_chosen && has_risky {
        argv.push("--force".into());
    }
    if evidence {
        argv.push("--evidence".into());
    }
    parent_arg(&mut argv, parent_window);
    Ok(argv)
}

pub fn issue_preview_args() -> Vec<String> {
    args(&["doctor", "--issue", "--json", "--preview"])
}

pub fn issue_submit_args(digest: &str, parent_window: Option<usize>) -> Vec<String> {
    let mut argv = args(&[
        "doctor", "--issue", "--json", "--stream", "--submit", digest,
    ]);
    parent_arg(&mut argv, parent_window);
    argv
}

/// An API key is neither copied by `Clone` nor exposed by debug formatting.
pub struct ApiKey(Zeroizing<String>);

impl ApiKey {
    pub fn new(key: String) -> Self {
        Self(Zeroizing::new(key))
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(<redacted>)")
    }
}

#[derive(Debug)]
pub enum AgentInput<'a> {
    Setup,
    ApiKey { provider: &'a str, key: ApiKey },
    Consent { accept: bool },
    Ask { text: &'a str },
    Stop,
}

#[derive(Serialize)]
#[serde(untagged)]
enum InputObject<'a> {
    Action {
        #[serde(rename = "type")]
        kind: &'static str,
    },
    ApiKey {
        key: &'a str,
        provider: &'a str,
        #[serde(rename = "type")]
        kind: &'static str,
    },
    Consent {
        accept: bool,
        #[serde(rename = "type")]
        kind: &'static str,
    },
    Ask {
        text: &'a str,
        #[serde(rename = "type")]
        kind: &'static str,
    },
}

/// The caller writes these bytes once, then drops the buffer. Debug never
/// prints the line, as even a generic input buffer may contain an API key.
pub struct StdinLine(Zeroizing<Vec<u8>>);

impl StdinLine {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for StdinLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StdinLine(<redacted>)")
    }
}

pub const MAX_STDIN_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputError {
    TooLong { excess_bytes: usize },
    Encode,
}

/// The limit covers the JSON bytes on the wire, not the unescaped text.
pub fn stdin_line(input: &AgentInput<'_>) -> Result<StdinLine, InputError> {
    let object = match input {
        AgentInput::Setup => InputObject::Action { kind: "setup" },
        AgentInput::ApiKey { provider, key } => InputObject::ApiKey {
            key: &key.0,
            provider,
            kind: "api_key",
        },
        AgentInput::Consent { accept } => InputObject::Consent {
            accept: *accept,
            kind: "consent",
        },
        AgentInput::Ask { text } => InputObject::Ask { text, kind: "ask" },
        AgentInput::Stop => InputObject::Action { kind: "stop" },
    };
    encode_line(&object)
}

/// One JSON object and its newline, for a `ck` stream's input. The limit
/// covers the JSON bytes on the wire, not the unescaped text.
pub(crate) fn encode_line(object: &impl Serialize) -> Result<StdinLine, InputError> {
    // Size the buffer before writing the secret so encoding does not leave
    // copies behind as the vector grows. Count exactly for oversized input.
    let size = encoded_len(object).map_err(|_| InputError::Encode)? + 1;
    if size > MAX_STDIN_BYTES {
        return Err(InputError::TooLong {
            excess_bytes: size - MAX_STDIN_BYTES,
        });
    }
    let mut line = Zeroizing::new(Vec::with_capacity(size));
    serde_json::to_writer(&mut *line, object).map_err(|_| InputError::Encode)?;
    line.push(b'\n');
    Ok(StdinLine(line))
}

pub(crate) fn encoded_len(value: &impl Serialize) -> serde_json::Result<usize> {
    #[derive(Default)]
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count::default();
    serde_json::to_writer(&mut count, value)?;
    Ok(count.0)
}
