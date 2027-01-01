use std::sync::OnceLock;

use alfonso_core::panes::doctor::{CalledFrom, Fold};
use serde_json::Value;

use crate::source::doctor::Recording;
use crate::state::App;

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../fixtures/ck-doctor-stream-v1/check/",
            $name,
            ".stdout.jsonl"
        ))
    };
}

pub(super) const FINDINGS: &str = sample!("findings");
pub(super) const ADVICE: &str =
    include_str!("../../../fixtures/ck-doctor-stream-v1-0.25.69/check/module-advice.stdout.jsonl");
const AT: i64 = 1_792_837_440_000;

#[cfg(test)]
pub(crate) const NAMES: &[&str] = &[
    "doctor-checking",
    "doctor-found",
    "doctor-advice",
    "doctor-explains",
    "doctor-healthy",
    "doctor-daemon-down",
    "doctor-no-checks",
    "doctor-repeated",
    "doctor-refused",
    "doctor-older-ck",
    "doctor-no-ck",
    "doctor-cant-start",
    "doctor-stopped",
    "doctor-fine-open",
    "doctor-long",
    "doctor-fix-steps",
    "doctor-fix-steps-risky",
    "doctor-fix-waiting",
    "doctor-fix-applying",
    "doctor-fix-fixed",
    "doctor-fix-progress",
    "doctor-fix-part-result",
    "doctor-fix-changed",
    "doctor-fix-still-there",
    "doctor-fix-declined",
    "doctor-fix-cancelled",
    "doctor-fix-gone",
    "doctor-fix-stopped",
    "doctor-fix-back",
];

fn refused(alfonso: &str) -> CalledFrom {
    CalledFrom::RefusedMessage {
        alfonso: alfonso.into(),
        at: Some("10:12".into()),
    }
}

fn stream(stdout: &'static str, exit: i32) -> Recording {
    Recording::Stream {
        stdout,
        lines: usize::MAX,
        exit: Some(exit),
    }
}

pub(crate) fn show(s: &mut App, name: &str) {
    if let Some(fix) = name.strip_prefix("doctor-fix-") {
        return show_fix(s, fix);
    }
    use CalledFrom::{CantReach, CommandList};
    let short = |exit| Recording::Stream {
        stdout: FINDINGS,
        lines: 20,
        exit,
    };
    let (recording, from) = match name {
        "doctor-checking" => (short(None), refused("Stella")),
        "doctor-found" | "doctor-fine-open" => (stream(FINDINGS, 1), refused("Stella")),
        "doctor-advice" => (stream(ADVICE, 1), CommandList),
        "doctor-explains" => (stream(sample!("explains-from"), 1), refused("vault")),
        "doctor-healthy" => (stream(sample!("healthy"), 0), CommandList),
        "doctor-daemon-down" => {
            crate::module_health::scenes::unavailable(s);
            (stream(sample!("daemon-down"), 1), CantReach)
        }
        "doctor-no-checks" => (stream(sample!("no-checks"), 0), CommandList),
        "doctor-repeated" => (stream(sample!("repeated-key"), 0), CommandList),
        "doctor-refused" => (stream(sample!("refusal"), 2), CommandList),
        "doctor-older-ck" => (stream("", 2), CommandList),
        "doctor-no-ck" => (
            Recording::NotFound(&[
                "~/.local/share/cortexkit/cmd/ck",
                "~/.local/share/cortexkit/bin/ck",
            ]),
            CommandList,
        ),
        "doctor-cant-start" => (
            Recording::CantStart("~/.local/share/cortexkit/cmd/ck"),
            CommandList,
        ),
        "doctor-stopped" => (short(Some(1)), refused("Stella")),
        "doctor-long" => (
            stream(long_recording(), 1),
            refused(&"AveryLongAlfonsoName".repeat(12)),
        ),
        _ => unreachable!("unknown doctor scene {name}"),
    };
    s.doctor_recording = Some((recording, AT));
    s.open_doctor(s.windows.first_id(), from, None, None);
    if name == "doctor-fine-open" {
        super::toggle(s, crate::state::SCENE, Fold::Fine);
    }
}

// Made-up stress text replaces words in memory so the pinned doctor's
// samples stay exactly as the program produced them.
fn long_recording() -> &'static str {
    static LONG: OnceLock<String> = OnceLock::new();
    LONG.get_or_init(|| {
        FINDINGS
            .lines()
            .map(|line| {
                let mut event: Value = serde_json::from_str(line).unwrap();
                if event["type"] == "start" {
                    event["computer"] = "AveryLongComputerName".repeat(15).into();
                    for group in event["groups"].as_array_mut().unwrap() {
                        group["title"] = "AveryLongGroupName".repeat(12).into();
                    }
                } else if event["type"] == "finding" {
                    let finding = &mut event["finding"];
                    match finding["key"].as_str() {
                        Some("ck/disk.low_space") => {
                            let sentence: String = "Only a little space is left on the disk. "
                                .chars()
                                .cycle()
                                .take(499)
                                .collect();
                            finding["sentence"] = format!("{sentence}.").into();
                        }
                        Some("vault/cache.bad") => {
                            let path: String =
                                "long-example-path".chars().cycle().take(120).collect();
                            finding["sentence"] =
                                format!("The doctor could not read {path}.").into();
                            finding["explains_from"] = true.into();
                            finding["next"][0]["command"] =
                                format!("ck doctor --fix {path}{path}{path}").into();
                        }
                        _ => {}
                    }
                }
                event.to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

const FIX_AT: i64 = AT + 120_000;
pub(super) const SAFE: &str = "vault/first";
pub(super) const RISKY: &str = "vault/second";
pub(super) const MISSING: &str = "vault/missing";

macro_rules! fix_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../fixtures/ck-doctor-stream-v1/fix/",
            $name,
            ".stdout.jsonl"
        ))
    };
}

pub(super) const APPROVED: &str = fix_sample!("approved");
pub(super) const CANCELLED: &str = fix_sample!("cancelled");

const REPAIR_STEPS: &[&str] = &[
    "Backing up pauses for a few minutes",
    "The database is built anew from what can still be read",
    "A chat can lose an earlier part here if this computer had the only copy",
    "The damaged database is kept for 30 days",
];
pub(super) const REPAIR_PROGRESS: &str = "Reading the chats that can still be read…";
const REPAIR_RESULT: &str = "Repaired. 2 chats are missing an earlier part here.";

fn repair_check() -> &'static str {
    static CHECK: OnceLock<String> = OnceLock::new();
    CHECK.get_or_init(|| {
        matching_check()
            .lines()
            .map(|line| {
                let mut event: Value = serde_json::from_str(line).unwrap();
                if event["type"] == "finding" && event["finding"]["key"] == SAFE {
                    let finding = &mut event["finding"];
                    finding["owner"] = "Backup and Restore".into();
                    finding["sentence"] = "Backup and Restore: Its database is damaged.".into();
                    finding["fix"]["steps"] = serde_json::json!(REPAIR_STEPS);
                }
                event.to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn repair_stream(part_sentence: &str, last_step: Option<&str>) -> String {
    use serde_json::json;
    // Adapt the recorded stream to a repair with no other selected finding.
    let mut events: Vec<Value> = APPROVED
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .filter(|event: &Value| event["key"] != RISKY && !event["finding"].is_object())
        .collect();
    events[1]["fixes"].as_array_mut().unwrap().truncate(1);
    events[1]["fixes"][0]["owner"] = "Backup and Restore".into();
    events[1]["fixes"][0]["steps"] = json!(REPAIR_STEPS);
    events[2]["prompt"] = "Apply CortexKit doctor fixes: vault/first?".into();
    events[5]["part_sentence"] = part_sentence.into();
    events.last_mut().unwrap()["exit_code"] = 0.into();
    events.insert(
        5,
        json!({"type":"fix_progress", "key":SAFE, "sentence":REPAIR_PROGRESS, "done":3, "of":5}),
    );
    if let Some(last) = last_step {
        events.insert(
            6,
            json!({"type":"fix_progress", "key":SAFE, "sentence":last, "done":5, "of":5}),
        );
    }
    events
        .into_iter()
        .enumerate()
        .map(|(i, mut event)| {
            event["seq"] = json!(i + 1);
            event["schema"] = "ck.doctor.event/v1".into();
            event.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn repair() -> &'static str {
    static STREAM: OnceLock<String> = OnceLock::new();
    STREAM.get_or_init(|| repair_stream(REPAIR_RESULT, None))
}

#[cfg(test)]
pub(super) fn show_long_repair(s: &mut App, last: &str, result: &str) {
    static STREAM: OnceLock<String> = OnceLock::new();
    show_fix_from_recording(
        s,
        "progress",
        repair_check(),
        SAFE,
        tape(
            STREAM.get_or_init(|| repair_stream(result, Some(last))),
            Some(0),
        ),
        6,
        false,
    );
}

fn after_finding(line: &str) -> bool {
    line.contains("\"type\":\"finding\"") && line.contains("\"phase\":\"after\"")
}

fn still_there() -> &'static str {
    static STREAM: OnceLock<String> = OnceLock::new();
    // The real recording lists the refused key after the fix. Make the
    // check list the fixed key instead, to show a fix that ran but did not
    // clear the problem. The pinned stream is unchanged.
    STREAM.get_or_init(|| {
        APPROVED
            .lines()
            .map(|line| {
                if after_finding(line) {
                    let mut event: Value = serde_json::from_str(line).unwrap();
                    event["finding"]["key"] = SAFE.into();
                    event["finding"]["id"] = "first".into();
                    event.to_string()
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn ready_to_go_back() -> &'static str {
    static STREAM: OnceLock<String> = OnceLock::new();
    // The real check lists the refused finding again. Omit it here so the
    // scene can show going back when the recheck has nothing needing attention.
    STREAM.get_or_init(|| {
        APPROVED
            .lines()
            .filter(|line| !after_finding(line))
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn matching_check() -> &'static str {
    static MATCHING: OnceLock<String> = OnceLock::new();
    // The fix samples use fixture keys rather than the check's original keys.
    MATCHING.get_or_init(|| {
        FINDINGS
            .replace("vault/index.stale", SAFE)
            .replace("vault/cache.bad", RISKY)
            .replace("vault/backup.ready", MISSING)
    })
}

fn gone_check() -> &'static str {
    static GONE: OnceLock<String> = OnceLock::new();
    // The person can press Fix it on the cache finding before the doctor
    // discovers that it has gone. Keep that finding in the earlier check.
    GONE.get_or_init(|| {
        FINDINGS
            .replace("vault/index.stale", SAFE)
            .replace("vault/cache.bad", MISSING)
    })
}

pub(super) fn tape(
    stdout: &'static str,
    code: Option<i32>,
) -> crate::source::doctor::fix::Recording {
    crate::source::doctor::fix::Recording {
        stdout,
        code,
        at: FIX_AT,
    }
}

fn show_fix(s: &mut App, scene: &str) {
    let before = match scene {
        "gone" => gone_check(),
        "progress" | "part-result" => repair_check(),
        _ => matching_check(),
    };
    show_fix_from(s, scene, before);
}

#[cfg(test)]
pub(super) fn show_skip_without_an_attention_finding(s: &mut App) {
    show_fix_from(s, "gone", matching_check());
}

fn show_fix_from(s: &mut App, scene: &str, before: &'static str) {
    let (target, stdout, code, through, end) = match scene {
        "steps" => (SAFE, APPROVED, Some(1), 0, false),
        "steps-risky" => (RISKY, APPROVED, Some(1), 0, false),
        "waiting" => (SAFE, CANCELLED, Some(2), 3, false),
        "applying" => (SAFE, APPROVED, Some(1), 5, false),
        "fixed" => (SAFE, APPROVED, Some(1), usize::MAX, true),
        "progress" => (SAFE, repair(), Some(0), 6, false),
        "part-result" => (SAFE, repair(), Some(0), usize::MAX, true),
        "changed" => (SAFE, fix_sample!("changed-plan"), Some(0), usize::MAX, true),
        "still-there" => (SAFE, still_there(), Some(1), usize::MAX, true),
        "back" => (SAFE, ready_to_go_back(), Some(1), usize::MAX, true),
        "declined" => (SAFE, fix_sample!("declined"), Some(2), usize::MAX, true),
        "cancelled" => (SAFE, CANCELLED, Some(2), usize::MAX, true),
        "gone" => (
            MISSING,
            fix_sample!("all-skipped"),
            Some(2),
            usize::MAX,
            true,
        ),
        "stopped" => (SAFE, APPROVED, None, 5, true),
        _ => unreachable!("unknown fix scene {scene}"),
    };
    show_fix_from_recording(s, scene, before, target, tape(stdout, code), through, end);
}

fn show_fix_from_recording(
    s: &mut App,
    scene: &str,
    before: &'static str,
    target: &str,
    recording: crate::source::doctor::fix::Recording,
    through: usize,
    end: bool,
) {
    use crate::source::doctor::fix::Start;
    s.doctor_recording = Some((stream(before, 1), AT));
    s.open_doctor(
        s.windows.first_id(),
        if scene == "back" {
            refused("Stella")
        } else {
            CalledFrom::CommandList
        },
        None,
        None,
    );
    if through == 0 {
        let Some(opened) = super::active_mut(s, s.windows.first_id()) else {
            return;
        };
        opened.fix.steps = Some(target.into());
        opened.fix.recording = Some(recording);
        if scene == "steps-risky" {
            opened.fix.preview = Some(0.4);
        }
        return;
    }
    let read = s.data.doctor.as_ref().unwrap();
    let selected = read.fix.session.offer(&read.state, target).unwrap();
    let run = crate::instance::Run::current();
    // Drawing a recording proposes no press and never goes through the live starter.
    assert!(s.doctor_check.fix.start(
        &mut s.data,
        None,
        run,
        Start {
            selected,
            parent_window: None,
            recording: Some(recording)
        }
    ));
    s.doctor_check.fix.advance(through, end);
    s.doctor_check.take(&mut s.data);
}
