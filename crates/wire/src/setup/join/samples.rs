//! The recordings of `ck hub join --stream` that more than one crate's tests
//! read, each by its name.

macro_rules! recordings {
    ($($name:literal),+ $(,)?) => {
        /// Every recording, by its name and its lines.
        pub const ALL: &[(&str, &str)] = &[
            $((
                $name,
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../fixtures/ck-hub-join-stream-v1-pretag/",
                    $name,
                    ".jsonl"
                )),
            ),)+
        ];
    };
}

recordings!(
    "already-joined",
    "bad-answer",
    "both-empty-crossed",
    "both-empty-crossed-asked",
    "both-empty-joins",
    "both-empty-stays",
    "computer-not-there",
    "contents-unread",
    "continues",
    "declined",
    "declined-join",
    "empty",
    "empty-yes",
    "no-report-in-time",
    "not-now",
    "not-now-after-report",
    "not-now-null",
    "nothing-to-join",
    "one-stays-one-merges",
    "other-computer-names-its-hub",
    "other-computer-silent",
    "pending-changes",
    "renamed",
    "report-changed",
    "resume-applying",
    "resume-waiting",
    "second-start",
    "stdin-closed",
);

/// The lines of the recording `name`.
pub fn recording(name: &str) -> &'static str {
    ALL.iter()
        .find(|(known, _)| *known == name)
        .unwrap_or_else(|| panic!("no recording {name}"))
        .1
}
