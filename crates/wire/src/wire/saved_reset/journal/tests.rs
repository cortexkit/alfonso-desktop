use super::*;
use crate::wire::saved_reset::{Attempt, Tone, lost, settled};

const KEY: &str = "codex/test";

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
fn open_ids_from_both_existing_file_formats_survive_a_lost_reply() {
    let dir = Folder::new();
    let files = dir.files();
    for existing in [
        r#"{"codex/test":"existing-id"}"#,
        r#"{"open":{"codex/test":"existing-id"},"settled_imports":{"codex/test":"closed-id"}}"#,
    ] {
        fs::write(&files.path, existing).unwrap();
        let mut attempts = SavedResets::default();
        let sent = files.id_to_send(KEY, &mut attempts).unwrap();
        assert_eq!(
            sent.id(),
            "existing-id",
            "the open id on disk must be reused"
        );
        files.settle(&mut attempts, KEY.into(), sent, lost("lost connection"));
        let mut restarted = SavedResets::default();
        let retry = dir.files().id_to_send(KEY, &mut restarted).unwrap();
        assert_eq!(retry.id(), "existing-id");
        files.settle(
            &mut restarted,
            KEY.into(),
            retry,
            settled("A definite refusal also settles the id.", Tone::Failed),
        );
        assert!(!read(&files.path).unwrap().contains_key(KEY));
        let next = files.id_to_send(KEY, &mut restarted).unwrap();
        assert!(next.id().starts_with("desk-"));
        let written: Ids = serde_json::from_slice(&fs::read(&files.path).unwrap()).unwrap();
        assert_eq!(written[KEY], next.id());
    }
}

#[test]
fn without_a_saved_id_the_hold_has_no_request_to_send() {
    let dir = Folder::new();
    let files = dir.files();
    fs::create_dir(&files.path).unwrap();
    let mut attempts = SavedResets::default();
    assert!(files.id_to_send(KEY, &mut attempts).is_none());
    assert!(
        matches!(&attempts.attempts[KEY], Attempt::Ended { text, tone: Tone::Failed } if text.contains("nothing was sent"))
    );
}
