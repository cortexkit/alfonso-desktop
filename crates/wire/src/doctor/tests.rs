use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::issue::decode_issue_preview;
use super::*;

mod agent;
mod check;
mod fix_issue;

const CHECKS: &[&str] = &[
    "healthy",
    "findings",
    "no-checks",
    "daemon-down",
    "explains-from",
    "repeated-key",
    "refusal",
    "reader",
];
const FIXES: &[&str] = &[
    "approved",
    "declined",
    "cancelled",
    "changed-plan",
    "all-skipped",
];
const AGENTS: &[&str] = &[
    "api-key",
    "busy",
    "consent-declined",
    "provider-error",
    "question",
    "setup",
    "signin-refused",
    "stop-late",
];
const ISSUES: &[&str] = &[
    "approved",
    "cancelled",
    "changed-snapshot",
    "preview",
    "preview-gh-missing",
    "preview-gh-signed-in",
    "preview-gh-signed-out",
    "preview-with-words",
];

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/ck-doctor-stream-v1")
}

fn pretag_root() -> PathBuf {
    fixture_root().with_file_name("ck-doctor-stream-v1-0.25.69")
}

fn read_file(path: &str) -> String {
    fs::read_to_string(fixture_root().join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn stdout(path: &str) -> String {
    read_file(&format!("{path}.stdout.jsonl"))
}

fn exit(path: &str) -> i32 {
    read_file(&format!("{path}.exit")).trim().parse().unwrap()
}

fn replay(path: &str, mode: Mode, apply: impl FnMut(Line)) {
    replay_at(&fixture_root(), path, mode, apply);
}

fn replay_at(root: &Path, path: &str, mode: Mode, mut apply: impl FnMut(Line)) {
    let mut unknown = Vec::new();
    let stdout = fs::read_to_string(root.join(format!("{path}.stdout.jsonl"))).unwrap();
    for (index, line) in stdout.lines().enumerate() {
        let line = decode_line(mode, line.as_bytes()).unwrap_or_else(|error| {
            panic!(
                "{path}, line {} must be readable: {}",
                index + 1,
                error.reason
            )
        });
        assert!(line.unreadable_fields.is_empty(), "{path}: {line:?}");
        assert_eq!(line.seq, (index + 1) as u64, "{path}");
        if let Event::Unknown { kind, .. } = &line.event {
            unknown.push(kind.clone());
        }
        apply(Ok(line));
    }
    if path == "check/reader" {
        assert_eq!(unknown, ["future_event"]);
    } else {
        assert!(unknown.is_empty(), "{path}: {unknown:?}");
    }
}

#[test]
fn pretag_replays_every_mode_the_app_reads() {
    let root = pretag_root();
    for (folder, mode, cases) in [
        ("check", Mode::Check, CHECKS),
        ("check", Mode::Check, &["module-advice"][..]),
        ("fix", Mode::Fix, FIXES),
        ("agent", Mode::Agent, AGENTS),
        ("issue", Mode::Issue, ISSUES),
    ] {
        for name in cases {
            let path = format!("{folder}/{name}");
            if folder == "issue" && name.starts_with("preview") {
                let stdout = fs::read(root.join(format!("{path}.stdout.jsonl"))).unwrap();
                decode_issue_preview(&stdout).unwrap_or_else(|error| panic!("{path}: {error}"));
                continue;
            }
            let mut end = None;
            replay_at(&root, &path, mode, |line| {
                if let Event::End(event) = line.unwrap().event {
                    assert!(end.replace(event.exit_code).is_none(), "{path}");
                }
            });
            let exit = fs::read_to_string(root.join(format!("{path}.exit"))).unwrap();
            assert_eq!(end, Some(exit.trim().parse().unwrap()), "{path}");
        }
    }
}

fn assert_end<T: std::fmt::Debug + PartialEq>(path: &str, run: &Run<T>, outcome: T) {
    assert_eq!(
        run.completion,
        Completion::Ended {
            exit_code: exit(path),
            outcome
        },
        "{path} terminal outcome"
    );
    assert!(run.health.unreadable.is_empty());
    assert!(run.health.partial.is_empty());
    assert_eq!(run.health.sequence_mismatches, 0);
}

#[test]
fn pinned_ck_doctor_stream_v1_5_9a48e2df0b0358ed9bf2443429734fb8ecb2a26e() {
    let root = fixture_root();
    assert_eq!(
        hex::encode(Sha256::digest(fs::read(root.join("SHA256SUMS")).unwrap())),
        "fc830b77cab30c74cfd305238bc9f23d20c059f08a97b4626ebe95c67261ea33",
    );
    let manifest = |base: &Path| {
        let mut paths = BTreeSet::new();
        for line in fs::read_to_string(base.join("SHA256SUMS")).unwrap().lines() {
            let (expected, member) = line.split_once("  ").unwrap();
            let bytes =
                fs::read(base.join(member)).unwrap_or_else(|error| panic!("{member}: {error}"));
            assert_eq!(hex::encode(Sha256::digest(bytes)), expected, "{member}");
            assert!(
                paths.insert(member.to_owned()),
                "duplicate manifest entry: {member}"
            );
        }
        paths
    };
    let root_members = manifest(&root);
    let mut replayed = BTreeSet::new();
    for (folder, samples) in [
        ("check", CHECKS),
        ("fix", FIXES),
        ("agent", AGENTS),
        ("issue", ISSUES),
    ] {
        let members = manifest(&root.join(folder));
        let mut expected = BTreeSet::new();
        for name in samples {
            expected.insert(format!("{name}.stdout.jsonl"));
            expected.insert(format!("{name}.exit"));
            if folder == "agent" {
                expected.insert(format!("{name}.stdin.jsonl"));
            }
        }
        assert_eq!(members, expected, "replayed files in {folder}");
        replayed.extend(members.iter().map(|member| format!("{folder}/{member}")));
        replayed.insert(format!("{folder}/SHA256SUMS"));
    }
    assert_eq!(root_members, replayed);
    assert_eq!(
        root_members.len() + 6,
        76,
        "root manifest entries plus the manifest and five READMEs"
    );
}

fn line(mode: Mode, seq: u64, kind: &str, fields: Value) -> Line {
    let mut value = json!({"schema": "ck.doctor.event/v1", "seq": seq, "type": kind});
    value
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    decode_line(mode, &serde_json::to_vec(&value).unwrap())
}
