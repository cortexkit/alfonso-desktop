//! Recorded lines of `ck setup --stream` that more than one test reads.

pub const CHOOSE_REFUSED: &str = fixture!("ck-setup-stream-v1/choose-refused.jsonl");
pub const CHOOSE_NEEDS_MISSING: &str = fixture!("ck-setup-stream-v1/choose-needs-missing.jsonl");

/// The first question in a recorded `--choose` run.
pub fn checklist_line(stdout: &str) -> &str {
    stdout.lines().nth(1).unwrap()
}
