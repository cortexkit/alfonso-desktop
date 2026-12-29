use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::attachments::Staged;
use crate::wire::outbox::{Outbox, SavedFile, SendState, Sent};

struct Config(PathBuf);

impl Config {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("alfonso-drafts-store-{}-{number}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.0.join(FILE)).unwrap()
    }

    /// The names in the folder of files, sorted; none without a folder.
    fn files(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.0.join(FOLDER)) else {
            return Vec::new();
        };
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn open(&self) -> (Store, Drafts) {
        let (store, drafts) = Store::open(&self.0);
        (store, drafts.unwrap())
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn staged(name: &str, bytes: &[u8]) -> Staged {
    Staged {
        name: name.into(),
        mime: "text/plain".into(),
        bytes: Arc::from(bytes),
    }
}

/// An outbox whose one message waits with `files`.
fn outbox(files: Vec<Staged>) -> Outbox {
    let mut sent = Sent::for_test("See these", SendState::TryLater("no answer".into()));
    sent.agent = "agent_a".into();
    sent.files = files;
    Outbox {
        sent: vec![sent],
        editing: Vec::new(),
    }
}

fn drafts(outbox: &Outbox) -> Drafts {
    let mut drafts = Drafts::default();
    for (agent, sent) in outbox.kept() {
        drafts.set_sent(&agent, sent);
    }
    drafts
}

/// What comes back for the message after a restart.
fn back(drafts: &Drafts) -> Sent {
    let mut outbox = Outbox::default();
    outbox.restore_kept("agent_a", &drafts.sent["agent_a"], "closed");
    outbox.sent.remove(0)
}

#[test]
fn a_messages_files_stand_once_beside_the_drafts_and_come_back_whole() {
    let config = Config::new();
    let same = b"the same bytes";
    let outbox = outbox(vec![
        staged("one.txt", same),
        staged("two.txt", b"other bytes"),
        staged("copy of one.txt", same),
    ]);
    let (mut store, _) = config.open();
    store.save(drafts(&outbox)).unwrap();
    let mut names = vec![sha256(same), sha256(b"other bytes")];
    names.sort();
    assert_eq!(config.files(), names);
    let saved: serde_json::Value = serde_json::from_str(&config.text()).unwrap();
    let file = &saved["sent/agent_a"]["sent"][0]["files"][0];
    assert_eq!(file["name"], "one.txt");
    assert_eq!(file["sha256"], sha256(same));
    assert!(file.get("bytes").is_none(), "{file}");

    // A later save writes words alone: what stands in the file stays.
    let first = config.0.join(FOLDER).join(sha256(same));
    std::fs::write(&first, b"not written again").unwrap();
    let mut more = drafts(&outbox);
    more.set_text("agent_b", "half a thought".into());
    store.save(more).unwrap();
    assert_eq!(std::fs::read(&first).unwrap(), b"not written again");
    std::fs::write(&first, same).unwrap();

    let (_, read) = config.open();
    assert_eq!(read.sent, drafts(&outbox).sent);
    assert_eq!(back(&read).files, outbox.sent[0].files);
}

/// The drafts file as every version up to this one wrote it holds the bytes
/// themselves. It is read whole, and the next save gives each file its own.
#[test]
fn a_file_from_before_with_the_bytes_inside_loses_nothing() {
    let config = Config::new();
    let old = r#"{
        "agent_b": "half a thought",
        "sent/agent_a": {"sent": [{
            "id": "m1", "chat": ["opencode", "ses_a"], "text": "See this",
            "files": [{"name": "a.txt", "mime": "text/plain", "bytes": "aGVsbG8="}],
            "uploads": ["NotDone"], "at": 1, "state": {"try_later": "no answer"}, "waits": true
        }]}
    }"#;
    std::fs::write(config.0.join(FILE), old).unwrap();
    let (mut store, read) = config.open();
    let sent = back(&read);
    assert_eq!(sent.files, [staged("a.txt", b"hello")]);
    assert!(sent.resends(), "it waits as it did");
    assert!(config.files().is_empty(), "reading writes nothing");
    store.save(read.clone()).unwrap();
    assert_eq!(config.files(), [sha256(b"hello")]);
    assert!(!config.text().contains("aGVsbG8="));
    let (_, again) = config.open();
    assert_eq!(again.sent, read.sent);
    assert_eq!(again.messages["agent_b"].text, "half a thought");
}

#[test]
fn files_nothing_names_go_only_after_a_save_that_worked() {
    let config = Config::new();
    let (mut store, _) = config.open();
    store
        .save(drafts(&outbox(vec![staged("a.txt", b"hello")])))
        .unwrap();
    let folder = config.0.join(FOLDER);
    let cut_off = format!(".{}.new", sha256(b"cut off"));
    std::fs::write(folder.join(cut_off), b"cu").unwrap();
    std::fs::write(folder.join("notes.txt"), b"someone else's").unwrap();

    // A folder in the drafts file's place makes the save fail.
    let file = config.0.join(FILE);
    let kept = config.text();
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("in the way")).unwrap();
    assert!(store.save(Drafts::default()).is_err());
    assert_eq!(config.files().len(), 3, "a failed save removes nothing");
    std::fs::remove_dir_all(&file).unwrap();
    std::fs::write(&file, kept).unwrap();

    store.save(Drafts::default()).unwrap();
    assert_eq!(config.files(), ["notes.txt"]);
    std::fs::remove_file(folder.join("notes.txt")).unwrap();
    let (mut store, _) = config.open();
    store.save(Drafts::default()).unwrap();
    assert!(!folder.exists(), "an empty folder isn't left behind");
}

/// Without the drafts file nothing says which files are still wanted.
#[test]
fn an_unreadable_drafts_file_keeps_every_file_beside_it() {
    let config = Config::new();
    let (mut store, _) = config.open();
    store
        .save(drafts(&outbox(vec![staged("a.txt", b"hello")])))
        .unwrap();
    std::fs::write(config.0.join(FILE), "{half").unwrap();
    let (mut store, read) = Store::open(&config.0);
    assert!(read.is_err());
    store.save(Drafts::default()).unwrap();
    assert_eq!(config.files(), [sha256(b"hello")]);
}

/// A message whose file is gone or damaged stays with its words, says why it
/// can't go, and goes by no way the app has. Edit gives back what is left.
#[test]
fn a_message_whose_file_is_gone_stays_and_never_goes_without_it() {
    for damaged in [false, true] {
        let config = Config::new();
        let (mut store, _) = config.open();
        let outbox = outbox(vec![staged("a.txt", b"hello"), staged("b.txt", b"there")]);
        store.save(drafts(&outbox)).unwrap();
        let gone = config.0.join(FOLDER).join(sha256(b"hello"));
        if damaged {
            std::fs::write(&gone, b"jello").unwrap();
        } else {
            std::fs::remove_file(&gone).unwrap();
        }

        let (mut store, read) = config.open();
        let mut again = Outbox::default();
        again.restore_kept("agent_a", &read.sent["agent_a"], "closed");
        let sent = again.sent[0].clone();
        assert_eq!(sent.text, "See these");
        let words = crate::wire::files::Failure::Missing.words();
        assert_eq!(sent.state, SendState::NotSent(words.clone()));
        assert!(!sent.resends());
        assert_eq!(again.retry(&sent.id), None, "nothing sends it again");
        let retries = again.due_retries(1_000.);
        assert!(retries.due.is_empty());

        let mut tray = crate::panes::chat_files::ChatFiles::default();
        assert_eq!(tray.restore_editing("", &sent), "See these");
        assert_eq!(tray.staged, [staged("b.txt", b"there")]);
        assert_eq!(tray.note, Some(words));

        // It says so after another start too, and what is left stays.
        store.save(drafts(&again)).unwrap();
        assert_eq!(config.files().contains(&sha256(b"hello")), damaged);
        let (_, read) = config.open();
        assert!(matches!(back(&read).state, SendState::NotSent(_)));
    }
}

/// What a version of the app from before unsent messages kept their files reads
/// an entry as.
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Before {
    #[allow(dead_code)]
    Text(String),
    Quoting {
        text: String,
        quotes: Vec<crate::panes::room::quote_box::Quoted>,
    },
}

#[test]
fn an_unsent_messages_files_come_back_and_an_older_app_still_reads_its_words() {
    let config = Config::new();
    let (mut store, _) = config.open();
    let mut drafts = Drafts::default();
    drafts.set_text("agent_a", "See this".into());
    let files = [staged("a.txt", b"hello"), staged("b.txt", b"there")];
    let kept: Vec<_> = files.iter().map(SavedFile::of).collect();
    assert!(drafts.set_files("agent_a", kept.clone()));
    assert!(!drafts.set_files("agent_a", kept.clone()));
    // A file with no word beside it is kept as well.
    drafts.set_files("agent_b", kept[..1].to_vec());
    store.save(drafts).unwrap();

    let (mut store, read) = config.open();
    let mut tray = crate::panes::chat_files::ChatFiles::default();
    assert_eq!(tray.take_kept(&read.files["agent_a"]), files);
    assert!(tray.can_send(true));
    assert_eq!(read.messages["agent_a"].text, "See this");
    assert_eq!(read.files["agent_b"].len(), 1);
    assert!(!read.messages.contains_key("agent_b"), "it has no words");
    let old: std::collections::HashMap<String, Before> =
        serde_json::from_str(&config.text()).unwrap();
    assert!(matches!(&old["agent_a"], Before::Quoting { text, quotes }
            if text == "See this" && quotes.is_empty()));

    // One that is gone keeps its place, and the message waits for the person.
    std::fs::remove_file(config.0.join(FOLDER).join(sha256(b"hello"))).unwrap();
    let (_, read) = config.open();
    let mut tray = crate::panes::chat_files::ChatFiles::default();
    assert_eq!(tray.take_kept(&read.files["agent_a"]), files[1..]);
    assert_eq!(tray.lost[0].name(), "a.txt");
    assert!(!tray.can_send(true));
    assert_eq!(
        tray.kept().len(),
        2,
        "it is still named after another start"
    );
    assert!(tray.remove_lost(0) && tray.can_send(true));

    store.save(Drafts::default()).unwrap();
    assert!(config.files().is_empty());
}
