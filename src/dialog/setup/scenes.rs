//! Pictures of the setup sheet, drawn from Subconscious's recorded setup
//! streams (`fixtures/ck-setup-stream-v1/`), of Settings' Setup page, of
//! the page when CortexKit isn't running, and of the welcome and the
//! setup it opens as the whole window. Nothing here starts `ck`.

#[cfg(any(feature = "tooling", test))]
use std::sync::OnceLock;

#[cfg(any(feature = "tooling", test))]
use alfonso_core::setup::inputs::Entry;
#[cfg(any(feature = "tooling", test))]
use serde_json::Value;

#[cfg(any(feature = "tooling", test))]
use alfonso_core::panes::setup::open_app::Page;

#[cfg(any(feature = "tooling", test))]
pub(super) mod made_up;

#[cfg(any(feature = "tooling", test))]
use crate::source::setup::Recording;
use crate::state::App;

#[cfg(any(feature = "tooling", test))]
macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../fixtures/ck-setup-stream-v1/",
            $name,
            ".jsonl"
        ))
    };
}

#[cfg(any(feature = "tooling", test))]
pub(crate) const FULL: &str = sample!("full-install");
/// The administrator's question about three things, and what comes after it.
#[cfg(any(feature = "tooling", test))]
pub(super) const ALL_THREE: &str = sample!("operator-prompt-all-three");
/// The same question about one thing, left for later.
#[cfg(any(feature = "tooling", test))]
pub(super) const NOT_NOW: &str = sample!("operator-prompt-saved-keys-not-now");
#[cfg(any(feature = "tooling", test))]
pub(super) const UPDATE_FIRST: &str = sample!("update-first");
#[cfg(any(feature = "tooling", test))]
pub(crate) const WORDS: &str = sample!("recovery-words");
#[cfg(any(feature = "tooling", test))]
pub(super) const PLACED: &str =
    include_str!("../../../fixtures/ck-setup-stream-v1/first-install-app.jsonl");

#[cfg(any(feature = "tooling", test))]
macro_rules! open_answer {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../fixtures/ck-app-open-after-setup-v1/",
            $name,
            ".json"
        ))
    };
}

#[cfg(test)]
pub(super) const OPENED: &[u8] = open_answer!("opened");
#[cfg(any(feature = "tooling", test))]
pub(super) const BUSY: &[u8] = open_answer!("busy");
#[cfg(any(feature = "tooling", test))]
pub(super) const DOWNLOAD_CHANGED: &[u8] = open_answer!("download_changed");
#[cfg(any(feature = "tooling", test))]
pub(super) const FILES_DIFFER: &[u8] = open_answer!("files_differ");

/// A system prompt `ck` announces, written by hand: none of the recorded
/// streams has one. It follows Subconscious's setup-stream `prompt` line shape
/// and is played after the first 18 lines of the full install.
#[cfg(any(feature = "tooling", test))]
const PROMPT: &str = r#"{"schema":"ck.setup.event/v1","seq":19,"type":"prompt","sentence":"This computer asks for Touch ID or your password, to install CortexKit's background service."}"#;

#[cfg(any(feature = "tooling", test))]
const CHOOSE: &str = sample!("choose-needs-missing");

#[cfg(any(feature = "tooling", test))]
fn stream(stdout: &'static str, lines: usize, exit: Option<i32>) -> Recording {
    Recording::Stream {
        stdout,
        lines,
        exit,
    }
}

/// The scenes of the sheet: each recorded stream at its end, and the
/// drawn states partway through them.
#[cfg(test)]
pub(crate) const SHEET: &[&str] = &[
    "setup-plan",
    "setup-computer",
    "setup-progress",
    "setup-prompt",
    "setup-search-models",
    "setup-safety",
    "setup-words",
    "setup-words-again",
    "setup-choose",
    "setup-stopping",
    "setup-long",
    "setup-live",
    "setup-headings",
    "setup-update-first",
    "setup-update-first-failed",
    "setup-protection-on",
    "setup-protection-off",
    "setup-unfinished",
    "setup-no-result",
    "setup-too-old",
    "setup-no-ck",
    "setup-cant-start",
    "setup-full-install",
    "setup-failed-part",
    "setup-bad-args",
    "setup-bad-command",
    "setup-declined",
    "setup-leave-question",
    "setup-plan-changed",
    "setup-recovery-words",
    "setup-search-unavailable",
    "setup-stopped",
    "setup-stopped-recovery",
];

#[cfg(any(feature = "tooling", test))]
fn recording(name: &str) -> (Recording, Entry) {
    let run_again = Entry::RunAgain;
    let all = |stdout| (stream(stdout, usize::MAX, end_code(stdout)), run_again);
    match name {
        "setup-plan" => (stream(FULL, 3, None), run_again),
        "setup-computer" => (stream(FULL, 4, None), run_again),
        "setup-progress" | "setup-prompt" => (stream(FULL, 18, None), run_again),
        "setup-search-models" => (stream(FULL, 42, None), run_again),
        "setup-safety" => (stream(FULL, 46, None), run_again),
        "setup-words" => (stream(WORDS, 4, None), run_again),
        "setup-words-again" => (stream(WORDS, 6, None), run_again),
        "setup-choose" => (stream(CHOOSE, 2, None), Entry::Choose),
        "setup-stopping" => (stream(sample!("stopped"), 6, None), run_again),
        "setup-long" => (stream(long(), 18, None), run_again),
        "setup-live" => (stream(live_again(), LIVE_MID, None), run_again),
        "setup-headings" => (stream(ALL_THREE, 14, None), run_again),
        "setup-update-first" => (stream(UPDATE_FIRST, 3, None), run_again),
        "setup-update-first-failed" => all(sample!("update-first-failed")),
        "setup-protection-on" => all(sample!("protection-on")),
        "setup-protection-off" => all(sample!("protection-nobody-to-ask")),
        "setup-unfinished" => all(NOT_NOW),
        "setup-no-result" => (stream(FULL, 20, Some(1)), run_again),
        "setup-too-old" => (stream("", 0, Some(2)), run_again),
        "setup-no-ck" => (
            Recording::NotFound(&[
                "~/.local/share/cortexkit/cmd/ck",
                "~/.local/share/cortexkit/bin/ck",
            ]),
            run_again,
        ),
        "setup-cant-start" => (
            Recording::CantStart("~/.local/share/cortexkit/cmd/ck"),
            run_again,
        ),
        "setup-full-install" => all(FULL),
        "setup-failed-part" => all(sample!("failed-part")),
        "setup-bad-args" => all(sample!("bad-args")),
        "setup-bad-command" => all(sample!("bad-command")),
        "setup-declined" => all(sample!("declined")),
        "setup-leave-question" => all(sample!("leave-question")),
        "setup-plan-changed" => all(sample!("plan-changed")),
        "setup-recovery-words" => all(WORDS),
        "setup-search-unavailable" => all(sample!("search-unavailable")),
        "setup-stopped" => all(sample!("stopped")),
        "setup-stopped-recovery" => all(sample!("stopped-recovery")),
        _ => unreachable!("unknown setup scene {name}"),
    }
}

/// The exit a recording's `end` line names, which the process repeats.
#[cfg(any(feature = "tooling", test))]
fn end_code(stdout: &str) -> Option<i32> {
    let last: Value = serde_json::from_str(stdout.lines().last()?).ok()?;
    last["exit_code"].as_i64().map(|code| code as i32)
}

/// Opens the sheet over the window playing scene `name`'s recording.
#[cfg(any(feature = "tooling", test))]
pub(crate) fn show(s: &mut App, name: &str) {
    let (recording, entry) = recording(name);
    super::begin(s, s.windows.first_id(), entry, Some(recording));
    if name == "setup-unfinished" {
        *s.data.unfinished = left_undone();
    }
    if name == "setup-prompt" {
        s.setup_run.advance(&mut s.data, PROMPT, 0, 1, None);
    }
}

// Made-up long words stand in for setup's own in memory, so the pinned
// samples stay exactly as Subconscious recorded them.
#[cfg(any(feature = "tooling", test))]
fn long() -> &'static str {
    static LONG: OnceLock<String> = OnceLock::new();
    LONG.get_or_init(|| {
        FULL.lines()
            .map(|line| {
                let mut event: Value = serde_json::from_str(line).unwrap();
                match event["type"].as_str() {
                    Some("start") => {
                        event["version"] = "0.17.10-averylongprerelease".repeat(4).into()
                    }
                    Some("plan") => {
                        for part in event["parts"].as_array_mut().unwrap() {
                            part["name"] = "AVeryLongPartNameWithoutSpaces".repeat(5).into();
                            part["planned"] = "would install a very long phrase ".repeat(6).into();
                        }
                    }
                    Some("part") => {
                        event["text"] = "downloading a very long phrase ".repeat(6).into();
                    }
                    _ => {}
                }
                event.to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

/// A live run of `ck setup --stream` on a clean Mac, whose plan has 21
/// parts, too many for the parts list to show at once: a first run that
/// failed on the network, then Try again from line [`LIVE_FIRST`] + 1.
#[cfg(any(feature = "tooling", test))]
const LIVE: &str =
    include_str!("../../../fixtures/ck-setup-stream-live-v1/clean-mac-21-parts.jsonl");
/// The lines of [`LIVE`]'s first run.
#[cfg(any(feature = "tooling", test))]
const LIVE_FIRST: usize = 37;
/// The lines of [`live_again`] the mid-run scene plays: Agent Coordination,
/// the 18th part, has started to download.
#[cfg(any(feature = "tooling", test))]
const LIVE_MID: usize = 75;

/// [`LIVE`]'s second run, Try again, from its own `start` line on.
#[cfg(any(feature = "tooling", test))]
pub(crate) fn live_again() -> &'static str {
    let start = LIVE
        .match_indices('\n')
        .nth(LIVE_FIRST - 1)
        .map_or(LIVE.len(), |(at, _)| at + 1);
    &LIVE[start..]
}

/// What the recorded `ck stack status` of an unfinished setup lists.
#[cfg(any(feature = "tooling", test))]
pub(crate) fn left_undone() -> Vec<alfonso_core::stack::Unfinished> {
    let status = include_bytes!("../../../fixtures/ck-stack-v1/status-unfinished.json");
    alfonso_core::stack::decode_status(status)
        .and_then(|status| status.unfinished)
        .expect("the recording lists what is missing")
}

/// Settings' Setup page after a setup that left something undone.
#[cfg(any(feature = "tooling", test))]
fn settings_unfinished(s: &mut App) {
    settings_setup(s);
    *s.data.unfinished = left_undone();
}

/// The same with made-up long words, and nothing setup could take up.
#[cfg(any(feature = "tooling", test))]
fn settings_unfinished_long(s: &mut App) {
    settings_setup(s);
    let long = |at: usize| alfonso_core::stack::Unfinished {
        component: "made_up".into(),
        name: "AVeryLongNameWithoutSpaces".repeat(4 + at),
        text: "A sentence that goes on for a while. AVeryLongWordWithoutSpaces ".repeat(6),
        in_setup: false,
    };
    *s.data.unfinished = vec![long(0), long(1)];
}

/// Settings opened on its Setup page.
#[cfg(any(feature = "tooling", test))]
pub(crate) fn settings_setup(s: &mut App) {
    crate::panes::settings::scene(s, crate::panes::settings::Scene::Setup);
}

#[cfg(any(feature = "tooling", test))]
pub(crate) fn not_running(s: &mut App) {
    notice(s, alfonso_core::stack::Start::None);
}

#[cfg(any(feature = "tooling", test))]
pub(crate) fn starting(s: &mut App) {
    notice(s, alfonso_core::stack::Start::Waiting);
}

#[cfg(any(feature = "tooling", test))]
pub(crate) fn didnt_start(s: &mut App) {
    notice(s, alfonso_core::stack::Start::Failed);
}

#[cfg(any(feature = "tooling", test))]
pub(crate) fn start_refused(s: &mut App) {
    notice(s, alfonso_core::stack::Start::Refused);
}

/// The window with no link on a computer whose `ck` is installed but has
/// nothing set up: the welcome, never Start CortexKit.
#[cfg(any(feature = "tooling", test))]
pub(crate) fn not_set_up(s: &mut App) {
    welcome(s, alfonso_core::stack::Here::NotSetUp);
}

/// The welcome on a computer with no `ck`, where setup can't run.
#[cfg(any(feature = "tooling", test))]
pub(crate) fn not_installed(s: &mut App) {
    welcome(s, alfonso_core::stack::Here::NotInstalled);
}

#[cfg(any(feature = "tooling", test))]
fn welcome(s: &mut App, here: alfonso_core::stack::Here) {
    crate::module_health::scenes::unavailable(s);
    *s.data.stack = crate::source::stack::Read {
        here,
        start: alfonso_core::stack::Start::None,
    };
}

/// The welcome's setup as the whole window, where the sheet's scene
/// `sheet` stands in its recording.
#[cfg(any(feature = "tooling", test))]
pub(crate) fn window(s: &mut App, sheet: &str) {
    not_set_up(s);
    show(s, sheet);
    super::show_full(s, s.windows.first_id());
}

/// The question before the recovery words typed are skipped.
#[cfg(any(feature = "tooling", test))]
fn skip_question(s: &mut App) {
    let window = s.windows.first_id();
    crate::dialog::discard::show_to_skip(s, window, "Skip for now", None);
}

/// The setup program's window on a computer whose files say `here`, with
/// the regular app installed there or not.
#[cfg(any(feature = "tooling", test))]
fn program(s: &mut App, here: alfonso_core::stack::Here, app_installed: bool) {
    s.as_setup_program();
    crate::module_health::scenes::hinted(s, here);
    *s.data.app_installed = app_installed;
}

/// The setup program once its setup has finished.
#[cfg(any(feature = "tooling", test))]
fn program_done(s: &mut App) {
    program(s, alfonso_core::stack::Here::NotSetUp, false);
    show(s, "setup-full-install");
    super::show_full(s, s.windows.first_id());
}

#[cfg(any(feature = "tooling", test))]
fn program_open(s: &mut App, page: Page) {
    program_run(
        s,
        Entry::RunAgain,
        stream(made_up::last_page(), usize::MAX, Some(0)),
    );
    s.data.setup.as_mut().expect("played the install").open_app = page;
}

/// The setup program showing the run of `recording`, started from `entry`.
#[cfg(any(feature = "tooling", test))]
fn program_run(s: &mut App, entry: Entry, recording: Recording) {
    program(s, alfonso_core::stack::Here::NotSetUp, false);
    let which = s.windows.first_id();
    super::begin(s, which, entry, Some(recording));
    super::show_full(s, which);
}

#[cfg(any(feature = "tooling", test))]
fn refused(answer: alfonso_core::setup::open_app::Answer) -> Page {
    let alfonso_core::setup::open_app::Answer::NotOpened(refusal) = answer else {
        unreachable!("sample must be a refusal");
    };
    Page::NotOpened {
        sentence: refusal.sentence,
        next: refusal.next,
    }
}

#[cfg(any(feature = "tooling", test))]
fn open_refusal(s: &mut App, answer: &[u8]) {
    program_open(
        s,
        refused(alfonso_core::setup::open_app::read(answer, Some(1))),
    );
}

/// The setup program on a computer that has CortexKit and Alfonso, where
/// opening Alfonso has come to `page`.
#[cfg(any(feature = "tooling", test))]
fn program_already(s: &mut App, page: Page) {
    program(s, alfonso_core::stack::Here::Unknown, true);
    *s.data.open_installed = page;
}

/// The safety question of [`made_up::safety`] in the setup program.
#[cfg(any(feature = "tooling", test))]
fn program_safety(s: &mut App, levels: made_up::Levels, every_setting: bool) {
    program_run(
        s,
        Entry::RunAgain,
        stream(made_up::safety(levels), usize::MAX, None),
    );
    if every_setting {
        let which = s.windows.first_id();
        super::active_mut(s, which)
            .expect("the question is open")
            .every_setting = Some(made_up::SAFETY_ID);
    }
}

/// The window with no link, on a computer whose service manager says
/// CortexKit's service isn't running.
#[cfg(any(feature = "tooling", test))]
fn notice(s: &mut App, start: alfonso_core::stack::Start) {
    crate::module_health::scenes::unavailable(s);
    *s.data.stack = crate::source::stack::Read {
        here: alfonso_core::stack::Here::NotRunning,
        start,
    };
}

#[cfg(not(any(feature = "tooling", test)))]
pub(crate) const SCENES: &[crate::Scene] = &[];

/// The sample pages of restoring a vault on a replacement computer, as
/// setup would draw them (`recovery_scenes`).
#[cfg(not(any(feature = "tooling", test)))]
pub(crate) const RECOVERY: &[crate::Scene] = &[];

#[cfg(any(feature = "tooling", test))]
pub(crate) const RECOVERY: &[crate::Scene] = super::recovery_scenes::SCENES;

/// Seeds `server.describe`'s `operator_prompt` (`setup_required`) and its
/// part-alone capability in a scene or test as a read reply would.
pub(crate) fn service_setup_required(s: &mut App) {
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/server-describe-operator-prompt-v1/setup-required.json"
    ))
    .unwrap();
    let prompt = serde_json::from_value(sample["operator_prompt"].clone()).unwrap();
    crate::source::settings_reads::take_operator_prompt_offer(&mut s.data, Some(prompt), true);
}

#[cfg(any(feature = "tooling", test))]
pub(crate) const OPERATOR_PROMPT: &[crate::Scene] = super::operator_prompt_scenes::SCENES;
#[cfg(not(any(feature = "tooling", test)))]
pub(crate) const OPERATOR_PROMPT: &[crate::Scene] = &[];

#[cfg(any(feature = "tooling", test))]
pub(crate) const SCENES: &[crate::Scene] = &[
    ("setup-plan", |s| show(s, "setup-plan")),
    ("setup-computer", |s| show(s, "setup-computer")),
    ("setup-progress", |s| show(s, "setup-progress")),
    ("setup-prompt", |s| show(s, "setup-prompt")),
    ("setup-search-models", |s| show(s, "setup-search-models")),
    ("setup-safety", |s| show(s, "setup-safety")),
    ("setup-words", |s| show(s, "setup-words")),
    ("setup-words-again", |s| show(s, "setup-words-again")),
    ("setup-choose", |s| show(s, "setup-choose")),
    ("setup-stopping", |s| show(s, "setup-stopping")),
    ("setup-long", |s| show(s, "setup-long")),
    ("setup-live", |s| show(s, "setup-live")),
    ("setup-headings", |s| show(s, "setup-headings")),
    ("setup-update-first", |s| show(s, "setup-update-first")),
    ("setup-update-first-failed", |s| {
        show(s, "setup-update-first-failed")
    }),
    ("setup-protection-on", |s| show(s, "setup-protection-on")),
    ("setup-protection-off", |s| show(s, "setup-protection-off")),
    ("setup-unfinished", |s| show(s, "setup-unfinished")),
    ("setup-no-result", |s| show(s, "setup-no-result")),
    ("setup-too-old", |s| show(s, "setup-too-old")),
    ("setup-no-ck", |s| show(s, "setup-no-ck")),
    ("setup-cant-start", |s| show(s, "setup-cant-start")),
    ("setup-full-install", |s| show(s, "setup-full-install")),
    ("setup-failed-part", |s| show(s, "setup-failed-part")),
    ("setup-bad-args", |s| show(s, "setup-bad-args")),
    ("setup-bad-command", |s| show(s, "setup-bad-command")),
    ("setup-declined", |s| show(s, "setup-declined")),
    ("setup-leave-question", |s| show(s, "setup-leave-question")),
    ("setup-plan-changed", |s| show(s, "setup-plan-changed")),
    ("setup-recovery-words", |s| show(s, "setup-recovery-words")),
    ("setup-search-unavailable", |s| {
        show(s, "setup-search-unavailable")
    }),
    ("setup-stopped", |s| show(s, "setup-stopped")),
    ("setup-stopped-recovery", |s| {
        show(s, "setup-stopped-recovery")
    }),
    ("settings-setup", settings_setup),
    ("settings-setup-unfinished", settings_unfinished),
    ("settings-setup-unfinished-long", settings_unfinished_long),
    ("no-link-not-running", not_running),
    ("no-link-starting", starting),
    ("no-link-start-held", |s| {
        starting(s);
        s.outage.start_scene();
    }),
    ("no-link-didnt-start", didnt_start),
    ("no-link-start-refused", start_refused),
    ("no-link-not-set-up", not_set_up),
    ("no-link-not-installed", not_installed),
    ("setup-window-plan", |s| window(s, "setup-plan")),
    ("setup-window-computer", |s| window(s, "setup-computer")),
    ("setup-window-progress", |s| window(s, "setup-progress")),
    ("setup-window-prompt", |s| window(s, "setup-prompt")),
    ("setup-window-words", |s| window(s, "setup-words")),
    ("setup-window-words-skip", |s| {
        window(s, "setup-words");
        skip_question(s);
    }),
    ("setup-window-closing", |s| {
        window(s, "setup-progress");
        let lost = vec![alfonso_core::app_update::Unfinished::SetupRuns];
        crate::dialog::before_closing::scenes::over(s, lost);
    }),
    ("setup-window-failed", |s| window(s, "setup-failed-part")),
    ("setup-window-done", |s| window(s, "setup-full-install")),
    ("setup-window-long", |s| window(s, "setup-long")),
    ("setup-window-live", |s| window(s, "setup-live")),
    ("setup-program-welcome", |s| {
        program(s, alfonso_core::stack::Here::NotSetUp, false)
    }),
    ("setup-program-incomplete", |s| {
        program(s, alfonso_core::stack::Here::NotInstalled, false)
    }),
    ("setup-program-already", |s| {
        program(s, alfonso_core::stack::Here::Unknown, true)
    }),
    ("setup-program-no-app", |s| {
        program(s, alfonso_core::stack::Here::Unknown, false)
    }),
    ("setup-program-downloading", |s| {
        let recording = include_str!(
            "../../../fixtures/first-download-v1-pretag/bootstrap-download-progress.jsonl"
        );
        program_run(s, Entry::RunAgain, stream(recording, 4, None));
    }),
    ("setup-program-done", program_done),
    ("setup-program-open", |s| {
        program_open(s, Default::default())
    }),
    ("setup-program-opening", |s| program_open(s, Page::Opening)),
    ("setup-program-open-again", |s| open_refusal(s, BUSY)),
    ("setup-program-open-refused", |s| {
        open_refusal(s, DOWNLOAD_CHANGED)
    }),
    ("setup-program-open-files", |s| {
        open_refusal(s, FILES_DIFFER)
    }),
    ("setup-program-open-signature", |s| {
        open_refusal(s, open_answer!("signature_rejected"))
    }),
    ("setup-program-open-other", |s| {
        open_refusal(s, open_answer!("other_copy_running"))
    }),
    ("setup-program-open-failed", |s| {
        open_refusal(s, open_answer!("open_failed"))
    }),
    ("setup-program-open-no-answer", |s| open_refusal(s, b"")),
    ("setup-program-open-close", |s| {
        open_refusal(s, open_answer!("already_opened-macos"))
    }),
    ("setup-program-repaired", |s| {
        program_run(
            s,
            Entry::Alfonso,
            stream(made_up::repair(), usize::MAX, Some(0)),
        )
    }),
    ("setup-program-no-ck", |s| {
        program_run(s, Entry::Alfonso, Recording::NotFound(&[]))
    }),
    ("setup-program-already-opening", |s| {
        program_already(s, Page::Opening)
    }),
    ("setup-program-already-failed", |s| {
        program_already(
            s,
            refused(alfonso_core::setup::open_app::Answer::installed(
                alfonso_core::doctor::inputs::System::MacOs,
                false,
            )),
        )
    }),
    ("setup-program-already-no-ck", |s| {
        program_already(
            s,
            refused(alfonso_core::setup::open_app::Answer::not_complete()),
        )
    }),
    ("setup-program-safety", |s| {
        program_safety(s, made_up::Levels::First, false)
    }),
    ("setup-program-safety-current", |s| {
        program_safety(s, made_up::Levels::Current, false)
    }),
    ("setup-program-safety-closest", |s| {
        program_safety(s, made_up::Levels::Closest, false)
    }),
    ("setup-program-safety-long", |s| {
        program_safety(s, made_up::Levels::Long, false)
    }),
    ("setup-program-safety-settings", |s| {
        program_safety(s, made_up::Levels::Few, true)
    }),
    ("setup-safety-levels", |s| {
        super::begin(
            s,
            s.windows.first_id(),
            Entry::RunAgain,
            Some(stream(
                made_up::safety(made_up::Levels::Closest),
                usize::MAX,
                None,
            )),
        )
    }),
];
