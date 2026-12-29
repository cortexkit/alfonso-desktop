use super::*;
use crate::wire::saved_reset::{Attempt, Tone, lost, settled};

const KEY: &str = "codex/test";
const OTHER: &str = "codex/other";
const PRESSED: i64 = 1_784_030_430_000;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(new_id());
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn files(&self) -> ResetFiles {
        ResetFiles::new(self.0.join("saved-resets.json"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn open_ids_without_a_time_in_either_old_format_require_refresh() {
    let dir = Folder::new();
    let files = dir.files();
    for existing in [
        r#"{"codex/test":"existing-id","codex/other":"other-id"}"#,
        r#"{"open":{"codex/test":"existing-id","codex/other":"other-id"},"settled_imports":{"codex/test":"closed-id"}}"#,
    ] {
        fs::write(&files.path, existing).unwrap();
        let expired = need_refresh(&files, PRESSED);
        assert_eq!(expired.id(), "existing-id");
        let reopened = dir.files();
        assert_eq!(need_refresh(&reopened, PRESSED).id(), expired.id());
        assert!(reopened.retire(KEY, expired));
        let written = read(&files.path).unwrap();
        assert_eq!(
            written,
            Ids::from([(OTHER.into(), Entry::Legacy("other-id".into()))])
        );
        assert!(send_at(&files, PRESSED).id().starts_with("desk-"));
    }
}

fn send_at(files: &ResetFiles, at: i64) -> ResetRequest {
    let PreparedReset::Send(request) = files.prepare(KEY, at, &mut SavedResets::default()).unwrap()
    else {
        panic!("the press should be able to send");
    };
    request
}

fn need_refresh(files: &ResetFiles, at: i64) -> ResetRequest {
    let PreparedReset::Refresh(expired) =
        files.prepare(KEY, at, &mut SavedResets::default()).unwrap()
    else {
        panic!("an expired id must not be sent");
    };
    expired
}

#[test]
fn the_retry_deadline_is_strict_and_reopening_does_not_move_it() {
    let dir = Folder::new();
    let files = dir.files();
    let first = send_at(&files, PRESSED);
    assert_eq!(send_at(&files, PRESSED).id(), first.id());
    assert_eq!(
        send_at(&dir.files(), PRESSED + RETRY_MS - 1).id(),
        first.id()
    );
    let expired = need_refresh(&dir.files(), PRESSED + RETRY_MS);
    assert_eq!(expired.id(), first.id());
    assert_eq!(expired.record.first_pressed_ms, Some(PRESSED));
    assert_eq!(expired.earliest_read_ms(), Some(PRESSED));
    assert_eq!(
        need_refresh(&dir.files(), PRESSED + RETRY_MS + 1).id(),
        first.id()
    );
    assert_eq!(
        need_refresh(&dir.files(), PRESSED).id(),
        first.id(),
        "turning back the clock reopened the retry window"
    );
}

#[test]
fn invalid_and_future_times_are_never_sent() {
    let dir = Folder::new();
    let files = dir.files();
    for time in [
        "null",
        "-1",
        "0",
        "1784030430001",
        "1.5",
        "\"bad\"",
        "18446744073709551615",
    ] {
        fs::write(
            &files.path,
            format!(r#"{{"{KEY}":{{"id":"existing-id","first_pressed_ms":{time}}}}}"#),
        )
        .unwrap();
        let expired = need_refresh(&files, PRESSED);
        assert_eq!(expired.id(), "existing-id", "time: {time}");
        assert_eq!(expired.earliest_read_ms(), None, "time: {time}");
    }
    fs::remove_file(&files.path).unwrap();
    assert!(
        files
            .prepare(KEY, -1, &mut SavedResets::default())
            .is_none()
    );
    assert!(!files.path.exists());
}

#[test]
fn a_saved_reset_temp_name_collision_preserves_the_existing_file() {
    let dir = Folder::new();
    let files = dir.files();
    let temporary = files.path.with_extension("collision");
    fs::write(&files.path, b"last good journal").unwrap();
    fs::write(&temporary, b"other writer's data").unwrap();
    let error = replace(&files.path, &temporary, b"new journal").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&temporary).unwrap(), b"other writer's data");
    assert_eq!(fs::read(&files.path).unwrap(), b"last good journal");
}

#[test]
fn a_settled_attempt_closes_its_id_and_a_lost_reply_keeps_it() {
    let dir = Folder::new();
    let files = dir.files();
    let mut attempts = SavedResets::default();
    let first = send_at(&files, PRESSED);
    let id = first.id().to_owned();
    attempts.start(KEY.into());
    files.settle(&mut attempts, KEY.into(), first, lost("lost connection"));
    let retry = send_at(&dir.files(), PRESSED + 1);
    assert_eq!(retry.id(), id);
    files.settle(
        &mut attempts,
        KEY.into(),
        retry,
        settled("Definite refusal.", Tone::Failed),
    );
    assert!(read(&files.path).unwrap().is_empty());
    assert_ne!(send_at(&files, PRESSED + 2).id(), id);
}

#[test]
fn a_late_refresh_cannot_retire_a_newer_id_and_broken_files_are_left_alone() {
    let dir = Folder::new();
    let files = dir.files();
    let first = send_at(&files, PRESSED);
    let expired = need_refresh(&files, PRESSED + RETRY_MS);
    assert_eq!(expired.id(), first.id());
    assert!(files.retire(KEY, need_refresh(&files, PRESSED + RETRY_MS)));
    let next = send_at(&files, PRESSED + RETRY_MS);
    assert!(!files.retire(KEY, expired));
    assert_eq!(send_at(&files, PRESSED + RETRY_MS).id(), next.id());
    let expired = need_refresh(&files, PRESSED + 2 * RETRY_MS);
    let broken = br#"{"codex/test":{"first_pressed_ms":42}}"#;
    fs::write(&files.path, broken).unwrap();
    assert!(!reads(broken));
    assert!(!files.retire(KEY, expired));
    assert!(
        files
            .prepare(KEY, PRESSED, &mut SavedResets::default())
            .is_none()
    );
    assert_eq!(fs::read(&files.path).unwrap(), broken);
}

#[test]
fn without_a_saved_id_the_hold_has_no_request_to_send() {
    let dir = Folder::new();
    let files = dir.files();
    fs::create_dir(&files.path).unwrap();
    let mut attempts = SavedResets::default();
    assert!(files.prepare(KEY, PRESSED, &mut attempts).is_none());
    assert!(
        matches!(&attempts.attempts[KEY], Attempt::Ended { text, tone: Tone::Failed } if text.contains("nothing was sent"))
    );
}
