//! Drawing uses the clock selected when the window opens, not the machine's clock.

use std::{collections::BTreeMap, fs, path::Path};

use crate::palette::fence::window_sources;

// Include tests too: a test's own deadline is fine, but seeding a picture with
// the machine's date leaves the test dependent on the day it runs.
const SITES: &[(&str, &str, usize, &str)] = &[
    (
        "src/state.rs",
        "std::time::SystemTime::now()",
        1,
        "Implementation of the real window clock.",
    ),
    (
        "src/state.rs",
        "pub fn now_ms() -> i64 {",
        1,
        "The real clock supplied at window creation and used to stamp writes.",
    ),
    (
        "src/state.rs",
        "now_ms(),",
        4,
        "Stamp a message being sent or refused after the person presses Send.",
    ),
    (
        "src/state.rs",
        "None => outbox::refused(agent, text, files, \"\", now_ms()),",
        1,
        "Stamp a message that stays here because its Fonso is on another computer.",
    ),
    (
        "src/panes/computers/removal.rs",
        ".and_then(|flow| flow.confirm_drawn(true, crate::state::now_ms()))",
        2,
        "Whether the service’s end time of a device’s removal has passed when the person presses.",
    ),
    (
        "src/source/computer_removal/live.rs",
        "let now = crate::state::now_ms();",
        2,
        "The same end time, checked again before the removal is sent.",
    ),
    (
        "src/source/computer_removal/live.rs",
        "let now_ms = crate::state::now_ms();",
        2,
        "Judge the end time that a reply about a removal names.",
    ),
    (
        "src/desktop_icon.rs",
        "fs::File::open(&theme).and_then(|folder| folder.set_modified(std::time::SystemTime::now()));",
        1,
        "Make the icon theme’s folder newer than the desktop’s list of its pictures; never shown.",
    ),
    (
        "crates/wire/src/wire/picture_cache.rs",
        "self.tidy(SystemTime::now());",
        2,
        "Let go of saved pictures by the age of their files, which the computer’s clock stamps; never shown.",
    ),
    (
        "crates/wire/src/wire/picture_cache.rs",
        ".and_then(|file| file.set_modified(SystemTime::now()));",
        1,
        "Stamp a saved picture as used, as the computer’s clock stamps a file written; never shown.",
    ),
    (
        "crates/wire/src/wire/picture_cache.rs",
        "file.set_modified(SystemTime::now() - ago).unwrap();",
        1,
        "A test’s saved picture that was last used a while ago.",
    ),
    (
        "src/creatures/disk.rs",
        "SystemTime::now()",
        1,
        "Compare and update creature cache file times on the cache thread; never shown.",
    ),
    (
        "src/panes/ask_dialog/approval_view/access.rs",
        "let when = now_ms().max(s.model.now);",
        1,
        "Judge a vault card’s expiry at the press: the drawn clock moves once a minute, and a Decline past the deadline closes without sending.",
    ),
    (
        "src/source/desktop_account/host.rs",
        "after.and_then(|after| wait_for(after, chrono::Utc::now())),",
        1,
        "Turn the date on which the account service takes the next request into a wait; never shown.",
    ),
    (
        "src/panes/sign_ins/secrets/detail.rs",
        "let now = crate::state::now_ms();",
        2,
        "Judge the vault’s delete statement against its deadline at the press: the drawn clock moves once a minute, and an expired statement is refused without sending.",
    ),
    (
        "src/panes/sign_ins/recovery/driver.rs",
        "crate::state::now_ms()",
        2,
        "Check the actual recovery request deadline at a press or reply, and start a refused computer check’s wait when its reply lands. Stamp when confirm went so a later status can tell whether the vault reopened since then.",
    ),
    (
        "src/source/update.rs",
        "let told = opening.then(|| Run::ended_before(last, crate::state::now_ms()));",
        2,
        "Leave out an update that ended long ago, once, as its record is read after the start.",
    ),
    (
        "src/dialog/update/tests.rs",
        r##"&format!(r#""finished_at_ms":{}"#, crate::state::now_ms()),"##,
        2,
        "End the sample’s update just now for the real clock that decides whether it is told.",
    ),
    (
        "src/dialog/update/tests.rs",
        r##""finished_at_ms":crate::state::now_ms(),"error":{"##,
        2,
        "End the stopped sample just now for the same clock.",
    ),
    (
        "src/state/saved_files.rs",
        "let now = super::now_ms();",
        1,
        "Note when a new version first ran, before the window and its clock exist.",
    ),
    (
        "src/instance.rs",
        "self.clock_with(testing, crate::state::now_ms)",
        1,
        "Supply the real clock; the clock chosen for a scene does not read it.",
    ),
    (
        "src/source/desktop_account/wake.rs",
        "let (wall, steady) = (SystemTime::now(), Instant::now());",
        1,
        "Notice that the computer slept, to check the connections; never shown.",
    ),
    (
        "src/source/chat_list.rs",
        "use crate::state::now_ms;",
        1,
        "Name the clock for the read below.",
    ),
    (
        "src/source/chat_list.rs",
        "data.chat_drawn.answered(&steps, now_ms());",
        1,
        "Note when a wait of the Fonso’s was heard, which its countdown counts from: the drawn clock moves once a minute.",
    ),
    (
        "src/source/chat_list/sample.rs",
        "self.hold_chat_as(chat, &sample.opening(), crate::state::now_ms());",
        2,
        "Say when a sample’s chat was heard, as its watch would.",
    ),
    (
        "src/source/chat_list/sample.rs",
        "self.hold_chat_as(chat, &opening, crate::state::now_ms());",
        2,
        "Say when a sample’s chat was heard, as its watch would.",
    ),
    (
        "src/source/chat_list/sample.rs",
        "self.tell_sample_watch_at(chat, answer, at.unwrap_or_else(crate::state::now_ms));",
        1,
        "Say when a sample’s notice was heard, as its watch would.",
    ),
    (
        "src/source/chat_list/sample.rs",
        "self.take_sample_steps_at(steps, at.unwrap_or_else(crate::state::now_ms));",
        1,
        "Say when a sample’s steps were heard, for one whose picture sets no time.",
    ),
    (
        "src/source/chat_list/clock.rs",
        "(Instant::now(), SystemTime::now())",
        1,
        "Count the time the computer slept, so that a chat’s watch gone silent meanwhile is opened again at once, and date the copies of chats on disk; never shown.",
    ),
    (
        "src/source/approval_key/operator_local.rs",
        "Arc::new(|| (crate::state::now_ms(), Instant::now())),",
        2,
        "Bind the daemon’s wall deadline to monotonic time when its verified review arrives, before the window can see it.",
    ),
    (
        "src/source/approval_key.rs",
        "let receipt = ReceiptClock::new(crate::state::now_ms(), Instant::now());",
        2,
        "Bind a paired review’s wall and relative deadlines to the time its original notice reaches the presence stream, before the window takes it.",
    ),
    (
        "src/source/settings_safety.rs",
        "inbox.page.stamp(crate::state::now_ms());",
        2,
        "Stamp when a safety level landed, so the words beside its Undo start at \"just now\" rather than at the drawn clock’s last minute.",
    ),
    (
        "src/source/doctor.rs",
        "self.ended_at = Some(scene_at.unwrap_or_else(crate::state::now_ms));",
        1,
        "Stamp when a real check ended, for the head’s \"checked at\"; a recording carries its own time.",
    ),
    (
        "src/source/doctor/fix.rs",
        "self.scene_at.unwrap_or_else(crate::state::now_ms)",
        1,
        "Stamp a real fix’s result and exit; the recording supplies its own time.",
    ),
    (
        "src/source/doctor/agent.rs",
        "let fix_at = fix.as_ref().and_then(|_| live.then(crate::state::now_ms));",
        1,
        "Stamp an assistant’s real fix result or completed check; a scene uses its recorded check time.",
    ),
    (
        "src/source.rs",
        "held.settle(crate::state::now_ms()) || changed",
        4,
        "Say how long a module that stopped has been coming back, by when the app heard of it.",
    ),
    (
        "src/source/connection.rs",
        "held.settle(crate::state::now_ms()) || changed",
        2,
        "The same, when the connection’s own state changed.",
    ),
    (
        "src/source/status_page.rs",
        "Shown::apply(&mut data.health, |held| held.settle(crate::state::now_ms()));",
        2,
        "The same, when the status page read the list of modules.",
    ),
    (
        "src/hang_watch.rs",
        "let wall_ms = chrono::Utc::now().timestamp_millis();",
        1,
        "Date when a hang began, in the log line about it; never shown in the window.",
    ),
    (
        "src/source/analytics_reads.rs",
        "let at = analytics::now();",
        1,
        "Date the analytics request from the live source.",
    ),
    (
        "src/source/analytics_reads/tests.rs",
        "let at = Local::now();",
        3,
        "Test the live request’s calendar, not what the pane draws.",
    ),
    (
        "src/panes/ask_dialog/keep.rs",
        "at: Some(now_ms()),",
        1,
        "The design sample, which sends nothing, stamps its own kept question with the time Park for later was pressed, as Prefrontal would.",
    ),
    (
        "src/source/agent_dialogs/switch.rs",
        "let at_ms = crate::state::now_ms();",
        2,
        "Tell how long ago a move that stopped ended, as its notice arrives.",
    ),
    (
        "src/panes/ask_dialog/send.rs",
        "let params = asks::checked_answer_params(&id, text.trim(), revision, now_ms());",
        1,
        "Stamp an answer to an ask for its real request.",
    ),
    (
        "src/panes/ask_dialog/send.rs",
        "let now = now_ms();",
        1,
        "Refuse a command answer at its actual deadline, even between window clock ticks.",
    ),
    (
        "src/screen_tests.rs",
        "now_ms()",
        1,
        "Give local and paired test cards a deadline on the clock used at the press.",
    ),
    (
        "src/panes/ask_dialog/send.rs",
        "now_ms(),",
        1,
        "Stamp a real approval envelope.",
    ),
    (
        "src/panes/ask_dialog/send.rs",
        "asks::checked_dismiss_params(&id, revision, now_ms()),",
        1,
        "Stamp a real dismissal.",
    ),
    (
        "src/panes/ask_dialog/send.rs",
        "let params = asks::form_params(&id, &answers, revision, now_ms());",
        1,
        "Stamp a real form answer.",
    ),
    (
        "src/panes/ask_dialog/proposal.rs",
        "let at = now_ms();",
        2,
        "Stamp a real answer to a head’s proposal, with or without the picks from a Catalog persona’s lists.",
    ),
    (
        "src/panes/ask_dialog/proposal.rs",
        ".request(&opened.id, Answer::Approve, None, now_ms())",
        1,
        "Stamp a real answer to a head’s proposal.",
    ),
    (
        "crates/analytics/src/analytics.rs",
        "Local::now()",
        1,
        "Calendar for live analytics requests.",
    ),
    (
        "crates/analytics/src/analytics/spend.rs",
        "let now = chrono::Local::now().with_timezone(&Zone::Local);",
        2,
        "Unit tests of local analytics windows.",
    ),
    (
        "crates/wire/src/presence_system/linux.rs",
        "let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;",
        1,
        "Say how long the person has been away: the login service gives the time since when on the computer’s clock; never shown.",
    ),
    (
        "crates/wire/src/log.rs",
        "chrono::Utc::now().format(\"%Y-%m-%dT%H:%M:%S%.3fZ\")",
        1,
        "Timestamp log entries, not window text.",
    ),
    (
        "crates/wire/src/wire/asks.rs",
        "std::time::SystemTime::now()",
        1,
        "Request timestamp helper for writes about an ask.",
    ),
    (
        "crates/wire/src/wire/computers.rs",
        "std::time::SystemTime::now()",
        1,
        "Check when a device watch was last wanted.",
    ),
    (
        "crates/wire/src/wire/mod.rs",
        "std::time::SystemTime::now()",
        1,
        "Check when a snapshot watch was last wanted.",
    ),
    (
        "crates/wire/src/wire/mod.rs",
        "let now = std::time::SystemTime::now()",
        1,
        "Stamp a write and its unique attempt id.",
    ),
    (
        "crates/wire/src/wire/outbox.rs",
        "let nanos = std::time::SystemTime::now()",
        1,
        "Unique message and attempt ids, never shown in a picture.",
    ),
    (
        "crates/wire/src/wire/outbox.rs",
        "std::time::SystemTime::now()",
        1,
        "Schedule and stamp real sends.",
    ),
    (
        "crates/wire/src/wire/saved_reset.rs",
        "std::time::SystemTime::now()",
        1,
        "Unique request id for a saved reset.",
    ),
];

// A line that says `state::now_ms(…)` counts twice: once for the path, once
// for the call.
//
// Only identifiers and punctuation matter here. Keep byte positions so a
// call split over lines is still found and the error points to its source.
fn tokens(source: &str) -> Vec<(usize, &str)> {
    let mut chars = source.char_indices().peekable();
    let mut out = Vec::new();
    let word = |ch: char| ch.is_alphanumeric() || ch == '_';
    while let Some((start, ch)) = chars.next() {
        if ch.is_whitespace() {
            continue;
        }
        if word(ch) {
            while chars.next_if(|&(_, ch)| word(ch)).is_some() {}
        } else if ch == ':' {
            chars.next_if(|&(_, ch)| ch == ':');
        }
        let end = chars.peek().map_or(source.len(), |&(at, _)| at);
        out.push((start, &source[start..end]));
    }
    out
}

fn scan(root: &Path, dir: &Path, app: bool, check: &mut impl FnMut(&str, &str, usize)) {
    for entry in fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display())) {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            scan(root, &path, app, check);
        } else if path.extension().is_some_and(|ext| ext == "rs")
            && path
                .file_name()
                .is_some_and(|name| name != "wall_clock_sites.rs")
        {
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            let text = fs::read_to_string(&path).expect("Rust source");
            for triple in tokens(&text).windows(3) {
                let [a, b, c] = [triple[0].1, triple[1].1, triple[2].1];
                let wall = matches!(
                    (a, b, c),
                    (
                        "SystemTime"
                            | "Utc"
                            | "Local"
                            | "OffsetDateTime"
                            | "Zoned"
                            | "Timestamp"
                            | "DateTime",
                        "::",
                        "now" | "now_utc" | "now_local"
                    )
                );
                let helper = app
                    && matches!(
                        (a, b, c),
                        ("now_ms", "(", _) | ("state", "::", "now_ms") | ("analytics", "::", "now")
                    );
                if !wall && !helper {
                    continue;
                }
                let before = &text[..triple[0].0];
                let start = before.rfind('\n').map_or(0, |at| at + 1);
                let last = if a == "now_ms" { 1 } else { 2 };
                let last = triple[last].0 + triple[last].1.len();
                let after = &text[last..];
                let end = last + after.find('\n').unwrap_or(after.len());
                let line = text[start..end].trim();
                if !line.starts_with("//") {
                    check(
                        &name,
                        line,
                        before.bytes().filter(|&b| b == b'\n').count() + 1,
                    );
                }
            }
        }
    }
}

#[test]
fn wall_clock_reads_are_documented() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut remaining = BTreeMap::new();
    for &(path, line, count, reason) in SITES {
        assert!(
            !reason.trim().is_empty(),
            "missing reason for {path}: {line}"
        );
        assert!(
            remaining.insert(format!("{path}: {line}"), count).is_none(),
            "duplicate site: {path}: {line}"
        );
    }
    let mut unexpected = Vec::new();
    let window = window_sources(root).into_iter().map(|(_, dir)| (dir, true));
    // Chat rules live in the shared Alfonso Rules repository, not a local crate.
    let rules = ["core", "wire", "analytics", "settings", "catalog"]
        .map(|name| (root.join("crates").join(name).join("src"), false));
    for (dir, app) in window.chain(rules) {
        scan(root, &dir, app, &mut |path, line, number| match remaining
            .get_mut(&format!("{path}: {line}"))
        {
            Some(count) if *count > 0 => *count -= 1,
            _ => unexpected.push(format!("{path}:{number}: {line}")),
        });
    }
    assert!(
        unexpected.is_empty(),
        "wall-clock reads without a reason:\n{}",
        unexpected.join("\n")
    );
    remaining.retain(|_, count| *count != 0);
    assert!(
        remaining.is_empty(),
        "stale allowed clock sites: {remaining:?}"
    );
}
